use crate::{
    db::MongoDb,
    ethereum::EthereumClient,
    near::NearOneClickClient,
    models::{Intent, IntentStatus, Position, PositionStatus},
    zcash::ZcashClient,
    Error, Result,
};
use ethers::signers::Signer;
use chrono::Utc;
use ethers::types::U256;
use std::sync::Arc;
use tokio::time::{sleep, Duration};
use tracing::{error, info};
use bson::DateTime as BsonDateTime;

pub struct Orchestrator {
    db: MongoDb,
    eth_client: Arc<EthereumClient>,
    zcash_client: ZcashClient,
    near_client: NearOneClickClient,
}

impl Orchestrator {
    pub fn new(
        db: MongoDb,
        eth_client: Arc<EthereumClient>,
        zcash_client: ZcashClient,
        near_client: NearOneClickClient,
    ) -> Self {
        Self {
            db,
            eth_client,
            zcash_client,
            near_client,
        }
    }

    pub async fn run(&self) -> Result<()> {
        info!("Orchestrator started - polling every 10 seconds");
        
        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(10));
        
        loop {
            interval.tick().await;
            
            info!("Orchestrator tick - processing all states...");
            
            // Process all pending intents
            if let Err(e) = self.process_all_pending_intents().await {
                error!("Error processing pending intents: {}", e);
            }
            
            // Process withdrawing positions
            if let Err(e) = self.process_withdrawing_positions().await {
                error!("Error processing withdrawing positions: {}", e);
            }
        }
    }

    // Process all pending intents (combines both methods)
    async fn process_all_pending_intents(&self) -> Result<()> {
        let pending_intents = self.get_pending_intents().await?;
        
        info!("Found {} pending intents", pending_intents.len());
        
        for intent in pending_intents {
            info!("Processing intent: {} (status: {:?})", intent.id, intent.status);
            
            if let Err(e) = self.process_intent(&intent).await {
                error!("Error processing intent {}: {}", intent.id, e);
            }
        }
        
        Ok(())
    }

    // Get all pending intents (includes Pending, SwappingToWeth, DepositingToVault)
    async fn get_pending_intents(&self) -> Result<Vec<Intent>> {
        use mongodb::bson::doc;

        let intents = self
            .db
            .intents()
            .find(
                doc! {
                    "status": { "$in": ["pending", "swapping_to_weth", "depositing_to_vault"] }
                },
                None,
            )
            .await
            .map_err(|e| Error::Database(e.to_string()))?;

        use futures::TryStreamExt;
        intents.try_collect().await.map_err(|e| Error::Database(e.to_string()))
    }

    // Process a single intent based on its status
    async fn process_intent(&self, intent: &Intent) -> Result<()> {
        match intent.status {
            IntentStatus::Pending => self.check_near_deposit_status(intent).await,
            IntentStatus::SwappingToWeth => self.check_near_swap_status(intent).await,
            IntentStatus::DepositingToVault => self.deposit_to_vault(intent).await,
            _ => Ok(()),
        }
    }

    // Check if user has deposited ZEC to NEAR
    async fn check_near_deposit_status(&self, intent: &Intent) -> Result<()> {
        if let Some(deposit_address) = &intent.near_deposit_address {
            info!("Checking NEAR deposit status for intent {}", intent.id);

            let status = self.near_client.get_status(deposit_address).await?;

            match status.status.as_str() {
                "PENDING_DEPOSIT" => {
                    info!("Waiting for user to deposit ZEC to: {}", deposit_address);
                    // Stay in Pending status
                }
                "PROCESSING" => {
                    info!("NEAR detected deposit! Processing swap...");
                    // Update to SwappingToWeth
                    self.db
                        .update_intent_status(&intent.id, IntentStatus::SwappingToWeth)
                        .await?;
                }
                "SUCCESS" => {
                    // Swap already completed
                    info!(" NEAR swap completed! Moving to vault deposit");
                    
                    let amount_out = status.swap_details
                        .as_ref()
                        .and_then(|d| d.amount_out.clone())
                        .unwrap_or_default();
                    
                    self.update_intent_with_swap_result(&intent.id, &amount_out).await?;
                    
                    self.db
                        .update_intent_status(&intent.id, IntentStatus::DepositingToVault)
                        .await?;
                }
                "FAILED" | "REFUNDED" | "INCOMPLETE_DEPOSIT" => {
                    error!("NEAR swap failed/refunded: {}", status.status);
                    self.db
                        .update_intent_status(&intent.id, IntentStatus::Failed)
                        .await?;
                }
                _ => {
                    info!("Unknown NEAR status: {}", status.status);
                }
            }
        } else {
            // No deposit address yet - create NEAR quote
            info!("Intent {} missing NEAR deposit address - creating one...", intent.id);
            self.create_near_deposit_intent(intent).await?;
        }

        Ok(())
    }

    // Create NEAR deposit intent and get deposit address
    async fn create_near_deposit_intent(&self, intent: &Intent) -> Result<()> {
        info!("Creating NEAR deposit intent for: {}", intent.id);
        
        // Get your backend's ETH address for receiving ETH
        let eth_destination = format!("{:?}", self.eth_client.wallet.address());
        info!("ETH destination: {}", eth_destination);
        
        // For refunds, use the user's ZEC address
        let refund_address = &intent.user_zcash_address;
        info!("Refund address: {}", refund_address);
        
        // Create quote with dry=false for actual swap
        info!("Requesting NEAR quote for {} ZEC", intent.amount);
        
        let quote = self.near_client
            .create_zec_to_base_quote(
                &intent.amount,
                &eth_destination,
                refund_address,
                false, // dry=false for actual swap
            )
            .await
            .map_err(|e| {
                error!("NEAR quote failed: {}", e);
                e
            })?;
        
        info!("NEAR quote received!");
        info!("   Deposit address: {}", quote.deposit_address);
        info!("   Expected ETH: {}", quote.amount_out_formatted);
        info!("   Deadline: {}", quote.deadline);
        
        // Update intent with NEAR deposit address
        self.db
            .update_intent_near_deposit(&intent.id, &quote.deposit_address)
            .await
            .map_err(|e| {
                error!("Failed to save deposit address to DB: {}", e);
                e
            })?;
        
        info!("Saved deposit address to database");
        
        Ok(())
    }

    // Check NEAR swap status
    async fn check_near_swap_status(&self, intent: &Intent) -> Result<()> {
        if let Some(deposit_address) = &intent.near_deposit_address {
            info!("Checking NEAR swap progress for intent {}", intent.id);

            let status = self.near_client.get_status(deposit_address).await?;

            match status.status.as_str() {
                "SUCCESS" => {
                    let amount_out_formatted = status.swap_details
                        .as_ref()
                        .and_then(|d| d.amount_out_formatted.as_ref())
                        .map(|s| s.as_str())
                        .unwrap_or("unknown");
                    info!(" NEAR swap completed! ETH received: {}", amount_out_formatted);

                    let amount_out_raw = status.swap_details
                        .as_ref()
                        .and_then(|d| d.amount_out.clone())
                        .unwrap_or_default();

                    self.update_intent_with_swap_result(&intent.id, &amount_out_raw).await?;

                    self.db
                        .update_intent_status(&intent.id, IntentStatus::DepositingToVault)
                        .await?;
                }
                "FAILED" | "REFUNDED" | "INCOMPLETE_DEPOSIT" => {
                    error!("NEAR swap failed: {}", status.status);
                    self.db
                        .update_intent_status(&intent.id, IntentStatus::Failed)
                        .await?;
                }
                "PROCESSING" => {
                    info!("NEAR is processing the swap...");
                }
                "PENDING_DEPOSIT" => {
                    info!("Waiting for user to deposit ZEC...");
                }
                _ => {
                    info!("NEAR status: {}", status.status);
                }
            }
        }

        Ok(())
    }

    // Update intent with swap result
    async fn update_intent_with_swap_result(
        &self,
        intent_id: &str,
        eth_amount: &str,
    ) -> Result<()> {
        use mongodb::bson::doc;

        // Convert from smallest unit to ETH
        // NEAR returns in wei, so divide by 10^18
        let eth_wei: f64 = eth_amount.parse()
            .unwrap_or(0.0);
        let eth_formatted = format!("{}", eth_wei / 1e18);

        self.db
            .intents()
            .update_one(
                doc! { "id": intent_id },
                doc! {
                    "$set": {
                        "weth_received": eth_formatted,
                        "updated_at": mongodb::bson::DateTime::now()
                    }
                },
                None,
            )
            .await
            .map_err(|e| Error::Database(e.to_string()))?;

        Ok(())
    }

    // Deposit ETH to vault
    async fn deposit_to_vault(&self, intent: &Intent) -> Result<()> {
        info!("Depositing ETH to vault for intent {}", intent.id);

        let eth_amount_str = intent.weth_received.as_ref()
            .ok_or_else(|| Error::InvalidInput("No ETH amount received from swap".to_string()))?;

        let eth_amount_eth: f64 = eth_amount_str.parse()
            .map_err(|e| Error::InvalidInput(format!("Invalid ETH amount: {}", e)))?;

        let eth_amount_wei = (eth_amount_eth * 1e18) as u128;

        info!(" Depositing {} ETH ({} wei) to vault", eth_amount_eth, eth_amount_wei);

        let position_id = Self::generate_position_id(&intent.id);

        let (weth_amount, aweth_amount) = self.eth_client
            .create_position(position_id, eth_amount_wei)
            .await?;

        info!("Position created: WETH={}, aWETH={}", weth_amount, aweth_amount);

        let position = Position {
            id: uuid::Uuid::new_v4().to_string(),
            intent_id: intent.id.clone(),
            position_id_hash: hex::encode(position_id),
            amount_deposited: weth_amount.to_string(),
            protocol: intent.protocol.clone(),
            status: PositionStatus::Active,
            created_at: BsonDateTime::now(),
            withdrawal_tx_hash: None,
            withdrawal_near_address: None,
        };

        self.db.create_position(&position).await?;

        self.db
            .update_intent_status(&intent.id, IntentStatus::Active)
            .await?;

        info!(" Intent {} is now ACTIVE", intent.id);

        Ok(())
    }

    // Process withdrawing positions
    async fn process_withdrawing_positions(&self) -> Result<()> {
        use mongodb::bson::doc;

        let positions = self
            .db
            .positions()
            .find(
                doc! {
                    "status": "withdrawing"
                },
                None,
            )
            .await
            .map_err(|e| Error::Database(e.to_string()))?;

        use futures::TryStreamExt;
        let positions: Vec<Position> = positions
            .try_collect()
            .await
            .map_err(|e| Error::Database(e.to_string()))?;

        info!("Found {} withdrawing positions", positions.len());

        for position in positions {
            info!("🔍 Checking withdrawal status for position {}", position.id);
            
            if let Err(e) = self.track_withdrawal(&position).await {
                error!("Error tracking withdrawal for position {}: {}", position.id, e);
            }
        }

        Ok(())
    }

    // Track withdrawal progress
    async fn track_withdrawal(&self, position: &Position) -> Result<()> {
        if let Some(near_address) = &position.withdrawal_near_address {
            let status = self.near_client.get_status(near_address).await?;

            match status.status.as_str() {
                "SUCCESS" => {
                    info!(" Withdrawal complete for position {}", position.id);
                    self.db.update_position_status(&position.id, PositionStatus::Withdrawn).await?;
                }
                "FAILED" | "REFUNDED" => {
                    error!("Withdrawal failed for position {}", position.id);
                    self.db.update_position_status(&position.id, PositionStatus::Failed).await?;
                }
                _ => {
                    info!("Withdrawal processing: {}", status.status);
                }
            }
        }

        Ok(())
    }

    // Withdrawal: Swap ETH back to ZEC via NEAR (Called from API)
    pub async fn swap_eth_to_zec(
        &self,
        eth_amount: &str,
        user_zec_address: &str,
        position_id: &str, 
    ) -> Result<(String, String, String)> {
        info!("Creating NEAR withdrawal: {} ETH → {}", eth_amount, user_zec_address);

        let our_eth_address = format!("{:?}", self.eth_client.wallet.address());

        // Create NEAR quote (dry=false for actual swap)
        let quote = self.near_client
            .create_base_to_zec_quote(
                eth_amount,
                user_zec_address,
                &our_eth_address,
                false,
            )
            .await?;

        info!("NEAR withdrawal quote created");
        info!("   Deposit ETH to: {}", quote.deposit_address);
        info!("   User will receive: {} ZEC", quote.amount_out_formatted);

        // Send ETH to NEAR deposit address
        let eth_amount_wei = (eth_amount.parse::<f64>()
            .map_err(|e| Error::InvalidInput(format!("Invalid ETH amount: {}", e)))?
            * 1e18) as u128;

        let tx_hash = self.eth_client
            .send_eth(&quote.deposit_address, eth_amount_wei)
            .await?;

        info!(" ETH sent to NEAR! TX: {}", tx_hash);

        // Store NEAR deposit address in position for tracking
        self.db.update_position_near_withdrawal(&position_id, &quote.deposit_address).await?;

        // Submit tx hash to NEAR to speed up processing
        let submit_request = crate::near::SubmitDepositRequest {
            deposit_address: quote.deposit_address.clone(),
            tx_hash: tx_hash.clone(),
        };

        if let Err(e) = self.near_client.submit_deposit(submit_request).await {
            tracing::warn!("⚠️  Failed to submit deposit to NEAR (non-fatal): {}", e);
        }

        Ok((tx_hash, quote.amount_out_formatted, quote.deposit_address))
    }

    // Generate position ID from intent ID
    fn generate_position_id(intent_id: &str) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(intent_id.as_bytes());
        let result = hasher.finalize();
        let mut position_id = [0u8; 32];
        position_id.copy_from_slice(&result);
        position_id
    }
}
