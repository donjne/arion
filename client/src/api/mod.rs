use actix_web::{web, HttpResponse, Responder};
use crate::{
    models::*,
    db::MongoDb,
    ethereum::EthereumClient,
    zcash::ZcashClient,
    swapkit::SwapKitClient,
    near::NearOneClickClient,
    orchestrator::Orchestrator,
    Result,
    Error,
};
use chrono::Utc;
use ethers::signers::Signer;
use serde::{Deserialize, Serialize};
use ethers::types::U256;
use tracing::info;
use std::sync::Arc;
use bson::DateTime as BsonDateTime;
use serde_json::json;

#[derive(Clone)]
pub struct AppState {
    pub db: MongoDb,
    pub eth_client: Arc<EthereumClient>,
    pub zcash_client: ZcashClient,
    pub swapkit_client: SwapKitClient,
    pub near_client: NearOneClickClient,
    pub orchestrator: Arc<Orchestrator>,
}


pub async fn health() -> impl Responder {
    HttpResponse::Ok().json(serde_json::json!({
        "status": "ok",
        "service": "Arion - Privacy-Preserving DeFi",
        "version": "0.1.0"
    }))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateIntentRequest {
    pub amount: String,
    pub protocol: String,
    pub source_address: String,
    pub return_address: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateIntentResponse {
    pub intent_id: String,
    pub position_id: String,
    pub status: String,
    pub message: String,
    pub near_deposit_address: Option<String>,
    pub instructions: String,
}

pub async fn create_intent(
    state: web::Data<AppState>,
    req: web::Json<CreateIntentRequest>,
) -> Result<HttpResponse> {
    info!("Creating new intent: {} ZEC", req.amount);

    let intent_id = uuid::Uuid::new_v4().to_string();
    let position_id = uuid::Uuid::new_v4().to_string();

    // Validate ZEC address
    if !state.zcash_client.validate_address(&req.return_address)? {
        return Err(Error::InvalidInput("Invalid Zcash return address".to_string()));
    }

    let intent = Intent {
        id: intent_id.clone(),
        position_id: position_id.clone(),
        user_zcash_address: req.return_address.clone(),
        near_deposit_address: None,
        amount: req.amount.clone(),
        protocol: req.protocol.clone(),
        status: IntentStatus::Pending,
        created_at: BsonDateTime::now(),
        updated_at: BsonDateTime::now(),
        swap_tx_hash: None,
        weth_received: None,
    };

    state.db.create_intent(&intent).await?;

    info!(" Intent created: {}", intent_id);

    Ok(HttpResponse::Ok().json(CreateIntentResponse {
        intent_id: intent_id.clone(),
        position_id,
        status: "pending".to_string(),
        message: "Intent created. Generating NEAR deposit address...".to_string(),
        near_deposit_address: None,
        instructions: "Check status endpoint in a few seconds for deposit address".to_string(),
    }))
}

async fn get_intent_status(
    path: web::Path<String>,
    state: web::Data<AppState>,
) -> Result<HttpResponse> {
    let intent_id = path.into_inner();
    
    let intent = state.db.get_intent(&intent_id).await?;
    
    let response = match intent.status {
        IntentStatus::Pending => {
            if let Some(deposit_address) = &intent.near_deposit_address {
                json!({
                    "intent_id": intent.id,
                    "position_id": intent.position_id,
                    "status": "Pending",
                    "deposit_address": deposit_address,
                    "amount": intent.amount,
                    "instructions": format!("Send {} ZEC from your shielded wallet to: {}", intent.amount, deposit_address),
                    "next_steps": [
                        "1. Open your Zashi wallet",
                        "2. Send → To transparent address",
                        format!("3. Amount: {} ZEC", intent.amount),
                        format!("4. To: {}", deposit_address),
                        "5. Confirm transaction",
                        "6. NEAR will automatically swap to ETH and deposit to Aave"
                    ]
                })
            } else {
                json!({
                    "intent_id": intent.id,
                    "position_id": intent.position_id,
                    "status": "generating_deposit_address",
                    "message": "Creating NEAR deposit address. Please wait..."
                })
            }
        }
        IntentStatus::SwappingToWeth => {
            json!({
                "intent_id": intent.id,
                "position_id": intent.position_id,
                "status": "SwappingToWeth",
                "message": "NEAR is processing your ZEC → ETH swap...",
                "deposit_address": intent.near_deposit_address
            })
        }
        IntentStatus::DepositingToVault => {
            json!({
                "intent_id": intent.id,
                "position_id": intent.position_id,
                "status": "DepositingToVault",
                "message": "Depositing ETH to Aave vault...",
                "eth_received": intent.weth_received
            })
        }
        IntentStatus::Active => {
            // Get position details
            match state.db.get_position_by_intent_id(&intent.id).await {
                Ok(position) => {
                    json!({
                        "intent_id": intent.id,
                        "position_id": position.id,
                        "status": "Active",
                        "message": "✅ Position is active and earning yield on Aave!",
                        "amount_deposited": position.amount_deposited,
                        "created_at": position.created_at,
                        "view_position": format!("/api/position/{}", position.id),
                        "withdraw": format!("POST /api/position/{}/withdraw", intent.id)
                    })
                }
                Err(_) => {
                    json!({
                        "intent_id": intent.id,
                        "position_id": intent.position_id,
                        "status": "Active",
                        "message": "✅ Position is active and earning yield on Aave!",
                        "note": "Position details not found, but intent is active"
                    })
                }
            }
        }
        IntentStatus::ZcashReceived => {
            json!({
                "intent_id": intent.id,
                "position_id": intent.position_id,
                "status": "ZcashReceived",
                "message": "ZEC deposit detected, initiating swap..."
            })
        }
        IntentStatus::Withdrawing => {
            json!({
                "intent_id": intent.id,
                "position_id": intent.position_id,
                "status": "Withdrawing",
                "message": "Withdrawal in progress. ETH → ZEC swap via NEAR...",
                "note": "You will receive ZEC to your transparent address soon"
            })
        }
        IntentStatus::SwappingToZec => {
            json!({
                "intent_id": intent.id,
                "position_id": intent.position_id,
                "status": "SwappingToZec",
                "message": "NEAR is processing your ETH → ZEC swap..."
            })
        }
        IntentStatus::Completed => {
            json!({
                "intent_id": intent.id,
                "position_id": intent.position_id,
                "status": "Completed",
                "message": "✅ Withdrawal complete! ZEC has been sent to your address.",
                "note": "Check your transparent address, then shield your ZEC"
            })
        }
        IntentStatus::Failed => {
            json!({
                "intent_id": intent.id,
                "position_id": intent.position_id,
                "status": "Failed",
                "message": "❌ Intent failed. Please contact support or try again."
            })
        }
    };
    
    Ok(HttpResponse::Ok().json(response))
}

pub async fn list_intents(
    state: web::Data<AppState>,
) -> Result<HttpResponse> {
    use mongodb::bson::doc;
    use futures::TryStreamExt;

    let intents: Vec<Intent> = state.db
        .intents()
        .find(doc! {}, None)
        .await
        .map_err(|e| Error::Database(e.to_string()))?
        .try_collect()
        .await
        .map_err(|e| Error::Database(e.to_string()))?;

    Ok(HttpResponse::Ok().json(intents))
}

pub async fn get_position(
    state: web::Data<AppState>,
    id: web::Path<String>,
) -> Result<HttpResponse> {
    let position = state.db
        .get_position_by_intent(&id)
        .await?
        .ok_or_else(|| Error::NotFound(format!("Position {} not found", id)))?;

    let position_hash = hex::decode(&position.position_id_hash)
        .map_err(|e| Error::Internal(format!("Invalid position hash: {}", e)))?;

    let mut position_id_bytes = [0u8; 32];
    position_id_bytes.copy_from_slice(&position_hash);

    let vault_value = state.eth_client
        .get_position_value(position_id_bytes)
        .await?;

    Ok(HttpResponse::Ok().json(serde_json::json!({
        "position": position,
        "current_vault_value_wei": vault_value.to_string(),
        "current_vault_value_eth": format!("{}", vault_value.as_u128() as f64 / 1e18),
    })))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WithdrawRequest {
    pub return_address: String,
}

async fn withdraw_position(
    path: web::Path<String>,
    req: web::Json<WithdrawRequest>,
    state: web::Data<AppState>,
) -> Result<HttpResponse> {
    let position_id = path.into_inner();

    info!("Withdrawal requested for position: {}", position_id);

    let position = match state.db.get_position(&position_id).await {
        Ok(pos) => pos,
        Err(_) => {
            // If not found, try by intent ID
            info!("Position not found by ID, trying by intent_id...");
            state.db.get_position_by_intent_id(&position_id).await?
        }
    };

    if position.status != PositionStatus::Active {
        return Err(Error::InvalidInput("Position is not active".to_string()));
    }

    // Validate ZEC return address
    if !state.zcash_client.validate_address(&req.return_address)? {
        return Err(Error::InvalidInput("Invalid Zcash return address".to_string()));
    }

    info!("Closing position and withdrawing to: {}", req.return_address);

    // Convert position_id to bytes
    use sha2::{Sha256, Digest};
    let mut hasher = Sha256::new();
    hasher.update(position_id.as_bytes());
    let position_id_bytes: [u8; 32] = hasher.finalize().into();

    // Get our wallet address as recipient
    let recipient = state.eth_client.wallet.address();

    // Close position on Aave vault
    let eth_returned = state.eth_client
        .close_position(
            position_id_bytes,
            recipient,
            ethers::types::U256::zero()
        )
        .await?;

    info!(" Position closed. ETH returned: {} wei", eth_returned);

    // Convert to ETH string
    let eth_amount_str = format!("{}", eth_returned.as_u128() as f64 / 1e18);

    // Create NEAR withdrawal (swap ETH → ZEC)
    // Pass position_id as third parameter
    let (tx_hash, expected_zec, near_deposit_addr) = state.orchestrator
        .swap_eth_to_zec(&eth_amount_str, &req.return_address, &position_id)  
        .await?;

    info!(" Withdrawal initiated: {}", tx_hash);

    // Update position status
    state.db
        .update_position_withdrawal_tx(&position_id, &tx_hash, PositionStatus::Withdrawing)
        .await?;

    Ok(HttpResponse::Ok().json(serde_json::json!({
        "status": "success",
        "message": "Withdrawal initiated via NEAR Intents",
        "eth_sent": eth_amount_str,
        "expected_zec": expected_zec,
        "eth_transaction": tx_hash,
        "near_deposit_address": near_deposit_addr,
        "recipient_zec_address": req.return_address,
        "instructions": [
            "1. ETH sent to NEAR Intents contract",
            "2. NEAR will swap ETH → ZEC",
            &format!("3. You will receive ~{} ZEC at: {}", expected_zec, req.return_address),
            "4. Once received, shield your ZEC by sending to your u1... address"
        ]
    })))
}

pub async fn check_zcash_transaction(
    state: web::Data<AppState>,
    tx_hash: web::Path<String>,
) -> Result<HttpResponse> {
    let tx = state.zcash_client.get_transaction(&tx_hash).await?;
    Ok(HttpResponse::Ok().json(tx))
}

async fn get_quote(
    body: web::Json<serde_json::Value>,
    data: web::Data<AppState>,
) -> Result<HttpResponse> {
    use crate::swapkit::QuoteRequest;

    let request = QuoteRequest {
        sell_asset: body["sell_asset"]
            .as_str()
            .ok_or_else(|| Error::Api("sell_asset required".to_string()))?
            .to_string(),
        buy_asset: body["buy_asset"]
            .as_str()
            .ok_or_else(|| Error::Api("buy_asset required".to_string()))?
            .to_string(),
        sell_amount: body["sell_amount"]
            .as_str()
            .ok_or_else(|| Error::Api("sell_amount required".to_string()))?
            .to_string(),
        source_address: body["source_address"]
            .as_str()
            .ok_or_else(|| Error::Api("source_address required".to_string()))?
            .to_string(),
        destination_address: body["destination_address"]
            .as_str()
            .ok_or_else(|| Error::Api("destination_address required".to_string()))?
            .to_string(),
        slippage: body["slippage"].as_f64(),
        providers: body["providers"].as_array().and_then(|arr| {
            Some(arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        }),
        affiliate: body["affiliate"].as_str().map(String::from),
        affiliate_fee: body["affiliate_fee"].as_u64().map(|v| v as u32),
        allow_smart_contract_sender: body["allow_smart_contract_sender"].as_bool(),
        allow_smart_contract_receiver: body["allow_smart_contract_receiver"].as_bool(),
        disable_security_checks: body["disable_security_checks"].as_bool(),
        include_tx: body["include_tx"].as_bool(),
        cf_boost: body["cf_boost"].as_bool(),
    };

    let quote = data.swapkit_client.get_quote(request).await?;
    Ok(HttpResponse::Ok().json(quote))
}

async fn get_price(
    body: web::Json<serde_json::Value>,
    data: web::Data<AppState>,
) -> Result<HttpResponse> {
    use crate::swapkit::{PriceRequest, TokenIdentifier};

    let tokens: Vec<TokenIdentifier> = body["tokens"]
        .as_array()
        .ok_or_else(|| Error::Api("tokens must be an array".to_string()))?
        .iter()
        .filter_map(|token| {
            token["identifier"]
                .as_str()
                .map(|id| TokenIdentifier {
                    identifier: id.to_string(),
                })
        })
        .collect();

    if tokens.is_empty() {
        return Err(Error::Api("No valid token identifiers provided".to_string()));
    }

    let request = PriceRequest {
        tokens,
        metadata: body["metadata"].as_bool().or(Some(true)),
    };

    let prices = data.swapkit_client.get_price(request).await?;
    Ok(HttpResponse::Ok().json(prices))
}

async fn track_swap(
    body: web::Json<serde_json::Value>,
    data: web::Data<AppState>,
) -> Result<HttpResponse> {
    use crate::swapkit::TrackRequest;

    let request = TrackRequest {
        hash: body["hash"].as_str().map(String::from),
        chain_id: body["chainId"].as_str().or(body["chain_id"].as_str()).map(String::from),
        deposit_address: body["depositAddress"]
            .as_str()
            .or(body["deposit_address"].as_str())
            .map(String::from),
    };

    if request.hash.is_none() && request.deposit_address.is_none() {
        return Err(Error::Api("Either hash+chainId or depositAddress required".to_string()));
    }

    let track_result = data.swapkit_client.track_swap(request).await?;
    Ok(HttpResponse::Ok().json(track_result))
}

async fn near_get_tokens(
    data: web::Data<AppState>,
) -> Result<HttpResponse> {
    let tokens = data.near_client.get_supported_tokens().await?;
    Ok(HttpResponse::Ok().json(serde_json::json!({
        "tokens": tokens
    })))
}

async fn near_request_quote(
    body: web::Json<crate::near::QuoteRequest>,
    data: web::Data<AppState>,
) -> Result<HttpResponse> {
    let quote = data.near_client.request_quote(body.into_inner()).await?;
    Ok(HttpResponse::Ok().json(quote))
}

async fn near_submit_deposit(
    body: web::Json<crate::near::SubmitDepositRequest>,
    data: web::Data<AppState>,
) -> Result<HttpResponse> {
    let result = data.near_client.submit_deposit(body.into_inner()).await?;
    Ok(HttpResponse::Ok().json(result))
}

async fn near_get_status(
    query: web::Query<std::collections::HashMap<String, String>>,
    data: web::Data<AppState>,
) -> Result<HttpResponse> {
    let deposit_address = query.get("depositAddress")
        .ok_or_else(|| Error::Api("depositAddress query parameter required".to_string()))?;

    let status = data.near_client.get_status(deposit_address).await?;
    Ok(HttpResponse::Ok().json(status))
}

async fn list_positions(state: web::Data<AppState>) -> Result<HttpResponse> {
    let positions = state.db.get_positions().await?;
    Ok(HttpResponse::Ok().json(positions))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/api")
            // Health
            .route("/health", web::get().to(health))

            // Intent management
            .route("/intent/create", web::post().to(create_intent))
            .route("/intent/{id}/status", web::get().to(get_intent_status))
            .route("/intents", web::get().to(list_intents))

            // Position management
            .route("/position/{id}", web::get().to(get_position))
            .route("/position/{id}/withdraw", web::post().to(withdraw_position))
            .route("/positions", web::get().to(list_positions))

            // Zcash
            .route("/zcash/tx/{hash}", web::get().to(check_zcash_transaction))

            // SwapKit endpoints (for price checking/comparison)
            .route("/swapkit/quote", web::post().to(get_quote))
            .route("/swapkit/price", web::post().to(get_price))
            .route("/swapkit/track", web::post().to(track_swap))


            // NEAR 1Click endpoints 
            .route("/near/tokens", web::get().to(near_get_tokens))
            .route("/near/quote", web::post().to(near_request_quote))
            .route("/near/deposit/submit", web::post().to(near_submit_deposit))
            .route("/near/status", web::get().to(near_get_status))
    );
}