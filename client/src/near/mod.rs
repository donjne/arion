use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE};
use tracing::info;

#[derive(Clone)]
pub struct NearOneClickClient {
    client: reqwest::Client,
    base_url: String,
    jwt_token: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteRequest {
    pub dry: bool,
    pub deposit_mode: String,           // "SIMPLE" or "MEMO"
    pub swap_type: String,              // "EXACT_INPUT", "EXACT_OUTPUT", "FLEX_INPUT", "ANY_INPUT"
    pub slippage_tolerance: u32,        // basis points (e.g., 100 = 1%)
    pub origin_asset: String,           // e.g., "nep141:arb-0x..."
    pub deposit_type: String,           // "ORIGIN_CHAIN" or "INTENTS"
    pub destination_asset: String,      // e.g., "nep141:sol-0x..."
    pub amount: String,                 // amount in smallest unit
    pub refund_to: String,              // refund address
    pub refund_type: String,            // "ORIGIN_CHAIN" or "INTENTS"
    pub recipient: String,              // recipient address
    pub recipient_type: String,         // "DESTINATION_CHAIN" or "INTENTS"
    pub deadline: String,               // ISO 8601 format
    #[serde(skip_serializing_if = "Option::is_none")]
    pub referral: Option<String>,       // optional referral
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteResponse {
    pub timestamp: String,
    pub signature: String,
    pub quote_request: QuoteRequestEcho,
    pub quote: Quote,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuoteRequestEcho {
    // Echo of the request
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub deposit_address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deposit_memo: Option<String>,
    pub amount_in: String,
    pub amount_in_formatted: String,
    pub amount_in_usd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_amount_in: Option<String>,
    pub amount_out: String,
    pub amount_out_formatted: String,
    pub amount_out_usd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_amount_out: Option<String>,
    pub deadline: String,
    pub time_when_inactive: String,
    pub time_estimate: u32,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusResponse {
    pub status: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swap_details: Option<SwapDetails>,
    pub quote_response: QuoteResponse,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwapDetails {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deposited_amount: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deposited_amount_formatted: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deposited_amount_usd: Option<String>,
    
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intent_hashes: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub near_tx_hashes: Option<Vec<String>>,
    
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_in: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_in_formatted: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_in_usd: Option<String>,
    
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_out: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_out_formatted: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_out_usd: Option<String>,
    
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slippage: Option<i32>,
    
    pub refunded_amount: String,
    pub refunded_amount_formatted: String,
    pub refunded_amount_usd: String,
    
    pub origin_chain_tx_hashes: Vec<OriginChainTxHash>,
    pub destination_chain_tx_hashes: Vec<DestinationChainTxHash>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginChainTxHash {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explorer_url: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DestinationChainTxHash {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explorer_url: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmitDepositRequest {
    pub tx_hash: String,
    pub deposit_address: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct TokenInfo {
    #[serde(rename = "assetId")]
    pub asset_id: String,
    pub decimals: u8,
    pub blockchain: String,
    pub symbol: String,
    pub price: String,
}

impl NearOneClickClient {
    pub fn new(base_url: String, jwt_token: Option<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
            base_url,
            jwt_token,
        }
    }

    // Get supported tokens
    pub async fn get_supported_tokens(&self) -> Result<Vec<TokenInfo>> {
        let url = format!("{}/v0/tokens", self.base_url);
        
        info!("🔍 Fetching NEAR tokens from: {}", url);
        
        let mut request = self.client.get(&url);
        
        if let Some(token) = &self.jwt_token {
            request = request.header("Authorization", format!("Bearer {}", token));
        }
        
        let response = request
            .send()
            .await
            .map_err(|e| Error::Internal(format!("Failed to fetch tokens: {}", e)))?;

        let status = response.status();
        if !status.is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(Error::Internal(format!("NEAR API error: {} - {}", status, error_text)));
        }

        let tokens: Vec<TokenInfo> = response
            .json()
            .await
            .map_err(|e| Error::Internal(format!("Failed to parse tokens: {}", e)))?;

        info!(" Successfully fetched {} tokens", tokens.len());
        Ok(tokens)
    }

    // Request quote
    pub async fn request_quote(&self, request: QuoteRequest) -> Result<QuoteResponse> {
        let url = format!("{}/v0/quote", self.base_url);
        
        let mut req = self.client.post(&url).json(&request);
        
        if let Some(token) = &self.jwt_token {
            req = req.header("Authorization", format!("Bearer {}", token));
        }
        
        let response = req
            .send()
            .await
            .map_err(|e| Error::Internal(format!("Failed to request quote: {}", e)))?;

        let status = response.status();
        if !status.is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(Error::Internal(format!("NEAR quote error: {}", error_text)));
        }

        let quote: QuoteResponse = response
            .json()
            .await
            .map_err(|e| Error::Internal(format!("Failed to parse quote response: {}", e)))?;

        Ok(quote)
    }

    // Helper: ZEC → BASE.ETH quote
    pub async fn create_zec_to_base_quote(
        &self,
        zec_amount: &str,
        recipient_eth_address: &str,
        refund_zec_address: &str,
        dry: bool,
    ) -> Result<Quote> {
        info!("Requesting NEAR quote: {} ZEC → BASE.ETH (dry={})", zec_amount, dry);
        
        // Convert ZEC amount to smallest unit (satoshis, 8 decimals)
        let zec_f64: f64 = zec_amount.parse()
            .map_err(|e| Error::InvalidInput(format!("Invalid ZEC amount: {}", e)))?;
        let zec_satoshis = (zec_f64 * 100_000_000.0) as u64;
        
        // Calculate deadline (1 hour from now)
        let deadline = chrono::Utc::now() + chrono::Duration::hours(1);
        let deadline_iso = deadline.to_rfc3339();
        
        let request = QuoteRequest {
            dry,
            deposit_mode: "SIMPLE".to_string(),
            swap_type: "EXACT_INPUT".to_string(),
            slippage_tolerance: 300, // 3%
            origin_asset: "nep141:zec.omft.near".to_string(),  
            deposit_type: "ORIGIN_CHAIN".to_string(),
            destination_asset: "nep141:base.omft.near".to_string(), 
            amount: zec_satoshis.to_string(),
            refund_to: refund_zec_address.to_string(),
            refund_type: "ORIGIN_CHAIN".to_string(),
            recipient: recipient_eth_address.to_string(),
            recipient_type: "DESTINATION_CHAIN".to_string(),
            deadline: deadline_iso,
            referral: Some("arion".to_string()),
        };
        
        let response = self.request_quote(request).await?;
        Ok(response.quote)
    }

    // Helper: BASE.ETH → ZEC quote
    pub async fn create_base_to_zec_quote(
        &self,
        eth_amount: &str,
        recipient_zec_address: &str,
        refund_eth_address: &str,
        dry: bool,
    ) -> Result<Quote> {
        info!("Requesting NEAR quote: {} BASE.ETH → ZEC (dry={})", eth_amount, dry);
        
        // Convert ETH amount to wei (18 decimals)
        let eth_f64: f64 = eth_amount.parse()
            .map_err(|e| Error::InvalidInput(format!("Invalid ETH amount: {}", e)))?;
        let eth_wei = (eth_f64 * 1e18) as u128;
        
        // Calculate deadline (1 hour from now)
        let deadline = chrono::Utc::now() + chrono::Duration::hours(1);
        let deadline_iso = deadline.to_rfc3339();
        
        let request = QuoteRequest {
            dry,
            deposit_mode: "SIMPLE".to_string(),
            swap_type: "EXACT_INPUT".to_string(),
            slippage_tolerance: 300, // 3%
            origin_asset: "nep141:base.omft.near".to_string(), 
            deposit_type: "ORIGIN_CHAIN".to_string(),
            destination_asset: "nep141:zec.omft.near".to_string(),
            amount: eth_wei.to_string(),
            refund_to: refund_eth_address.to_string(),
            refund_type: "ORIGIN_CHAIN".to_string(),
            recipient: recipient_zec_address.to_string(),
            recipient_type: "DESTINATION_CHAIN".to_string(),
            deadline: deadline_iso,
            referral: Some("arion".to_string()),
        };
        
        let response = self.request_quote(request).await?;
        Ok(response.quote)
    }

    // Get status
    pub async fn get_status(&self, deposit_address: &str) -> Result<StatusResponse> {
        let url = format!("{}/v0/status?depositAddress={}", self.base_url, deposit_address);
        
        let mut req = self.client.get(&url);
        
        if let Some(token) = &self.jwt_token {
            req = req.header("Authorization", format!("Bearer {}", token));
        }
        
        let response = req
            .send()
            .await
            .map_err(|e| Error::Internal(format!("Failed to get status: {}", e)))?;

        let status = response.status();
        if !status.is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(Error::Internal(format!("NEAR status error: {}", error_text)));
        }

        let status_response: StatusResponse = response
            .json()
            .await
            .map_err(|e| Error::Internal(format!("Failed to parse status response: {}", e)))?;

        Ok(status_response)
    }

    // Submit deposit
    pub async fn submit_deposit(&self, request: SubmitDepositRequest) -> Result<()> {
        let url = format!("{}/v0/deposit/submit", self.base_url);
        
        let mut req = self.client.post(&url).json(&request);
        
        if let Some(token) = &self.jwt_token {
            req = req.header("Authorization", format!("Bearer {}", token));
        }
        
        let response = req
            .send()
            .await
            .map_err(|e| Error::Internal(format!("Failed to submit deposit: {}", e)))?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(Error::Internal(format!("Submit deposit error: {}", error_text)));
        }

        Ok(())
    }
}