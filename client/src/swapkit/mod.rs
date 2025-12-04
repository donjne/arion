use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use reqwest::Client;

#[derive(Clone)]
pub struct SwapKitClient {
    client: reqwest::Client,
    api_key: String,
    base_url: String,
}

#[derive(Debug, Serialize)]
pub struct QuoteRequest {
    #[serde(rename = "sellAsset")]
    pub sell_asset: String,
    #[serde(rename = "buyAsset")]
    pub buy_asset: String,
    #[serde(rename = "sellAmount")]
    pub sell_amount: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub providers: Option<Vec<String>>,
    #[serde(rename = "sourceAddress")]
    pub source_address: String,
    #[serde(rename = "destinationAddress")]
    pub destination_address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slippage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affiliate: Option<String>,
    #[serde(rename = "affiliateFee", skip_serializing_if = "Option::is_none")]
    pub affiliate_fee: Option<u32>,
    #[serde(rename = "allowSmartContractSender", skip_serializing_if = "Option::is_none")]
    pub allow_smart_contract_sender: Option<bool>,
    #[serde(rename = "allowSmartContractReceiver", skip_serializing_if = "Option::is_none")]
    pub allow_smart_contract_receiver: Option<bool>,
    #[serde(rename = "disableSecurityChecks", skip_serializing_if = "Option::is_none")]
    pub disable_security_checks: Option<bool>,
    #[serde(rename = "includeTx", skip_serializing_if = "Option::is_none")]
    pub include_tx: Option<bool>,
    #[serde(rename = "cfBoost", skip_serializing_if = "Option::is_none")]
    pub cf_boost: Option<bool>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct QuoteResponse {
    #[serde(rename = "quoteId")]
    pub quote_id: Option<String>,
    pub routes: Vec<Route>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Route {
    pub providers: Vec<String>,
    #[serde(rename = "sellAsset")]
    pub sell_asset: String,
    #[serde(rename = "buyAsset")]
    pub buy_asset: String,
    #[serde(rename = "sellAmount")]
    pub sell_amount: String,
    #[serde(rename = "expectedBuyAmount")]
    pub expected_buy_amount: String,
    #[serde(rename = "expectedBuyAmountMaxSlippage")]
    pub expected_buy_amount_max_slippage: String,
    pub fees: Vec<Fee>,
    #[serde(rename = "estimatedTime")]
    pub estimated_time: EstimatedTime,
    #[serde(rename = "totalSlippageBps")]
    pub total_slippage_bps: f64,
    pub meta: Option<serde_json::Value>,
    // Optional fields that may be present in response
    #[serde(rename = "targetAddress")]
    pub target_address: Option<String>,
    #[serde(rename = "inboundAddress")]
    pub inbound_address: Option<String>,
    #[serde(rename = "approvalAddress")]
    pub approval_address: Option<String>,
    pub memo: Option<String>,
    pub legs: Option<Vec<serde_json::Value>>,
    pub warnings: Option<Vec<serde_json::Value>>,
    pub tx: Option<serde_json::Value>,
    pub expiration: Option<String>,
    #[serde(rename = "priceImpact")]
    pub price_impact: Option<f64>,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct Fee {
    #[serde(rename = "type")]
    pub fee_type: String,
    pub amount: String,
    pub asset: String,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct EstimatedTime {
    pub inbound: Option<u32>,
    pub swap: Option<u32>,
    pub outbound: Option<u32>,
    pub total: u32,
}

#[derive(Debug, Serialize)]
pub struct TrackRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(rename = "chainId", skip_serializing_if = "Option::is_none")]
    pub chain_id: Option<String>,
    #[serde(rename = "depositAddress", skip_serializing_if = "Option::is_none")]
    pub deposit_address: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct TrackResponse {
    #[serde(rename = "chainId")]
    pub chain_id: String,
    pub hash: String,
    pub block: Option<u64>,
    #[serde(rename = "type")]
    pub tx_type: String,
    pub status: String,
    #[serde(rename = "trackingStatus")]
    pub tracking_status: Option<String>,
    #[serde(rename = "fromAsset")]
    pub from_asset: String,
    #[serde(rename = "fromAmount")]
    pub from_amount: String,
    #[serde(rename = "fromAddress")]
    pub from_address: String,
    #[serde(rename = "toAsset")]
    pub to_asset: String,
    #[serde(rename = "toAmount")]
    pub to_amount: String,
    #[serde(rename = "toAddress")]
    pub to_address: String,
    #[serde(rename = "finalisedAt")]
    pub finalised_at: Option<u64>,
    pub meta: Option<serde_json::Value>,
    pub legs: Option<Vec<serde_json::Value>>,
}

#[derive(Debug, Serialize)]
pub struct PriceRequest {
    pub tokens: Vec<TokenIdentifier>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct TokenIdentifier {
    pub identifier: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct PriceResponse {
    pub identifier: String,
    pub provider: Option<String>,
    pub price_usd: f64,
    pub timestamp: u64,
    pub cg: Option<CoinGeckoMetadata>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct CoinGeckoMetadata {
    pub id: String,
    pub name: String,
    pub market_cap: Option<f64>,
    pub total_volume: Option<f64>,
    pub price_change_24h_usd: Option<f64>,
    pub price_change_percentage_24h_usd: Option<f64>,
}

impl SwapKitClient {
    pub fn new(api_key: String) -> Self {
        Self {
            client: reqwest::Client::new(),
            api_key,
            base_url: "https://api.swapkit.dev".to_string(),
        }
    }

    // Get swap quote
    pub async fn get_quote(&self, request: QuoteRequest) -> Result<QuoteResponse> {
        let response = self.client
            .post(format!("{}/quote", self.base_url))
            .header("Content-Type", "application/json")
            .header("x-api-key", &self.api_key)
            .json(&request)
            .send()
            .await
            .map_err(|e| Error::SwapKit(format!("Quote request failed: {}", e)))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(Error::SwapKit(format!(
                "Quote API error: HTTP {} - {}",
                status, body
            )));
        }

        response
            .json()
            .await
            .map_err(|e| Error::SwapKit(format!("Failed to parse quote response: {}", e)))
    }

    // Track swap transaction
    pub async fn track_swap(&self, request: TrackRequest) -> Result<TrackResponse> {
        let response = self.client
            .post(format!("{}/track", self.base_url))
            .header("Content-Type", "application/json")
            .header("x-api-key", &self.api_key)
            .json(&request)
            .send()
            .await
            .map_err(|e| Error::SwapKit(format!("Track request failed: {}", e)))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(Error::SwapKit(format!(
                "Track API error: HTTP {} - {}",
                status, body
            )));
        }

        response
            .json()
            .await
            .map_err(|e| Error::SwapKit(format!("Failed to parse track response: {}", e)))
    }

    // Get token prices
    pub async fn get_price(&self, request: PriceRequest) -> Result<Vec<PriceResponse>> {
        let response = self.client
            .post(format!("{}/price", self.base_url))
            .header("Content-Type", "application/json")
            .header("x-api-key", &self.api_key)
            .json(&request)
            .send()
            .await
            .map_err(|e| Error::SwapKit(format!("Price request failed: {}", e)))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(Error::SwapKit(format!(
                "Price API error: HTTP {} - {}",
                status, body
            )));
        }

        response
            .json()
            .await
            .map_err(|e| Error::SwapKit(format!("Failed to parse price response: {}", e)))
    }

    // Convenience methods for ZEC ↔ WETH swaps
    pub async fn get_zec_to_weth_quote(
        &self,
        zec_amount: &str,
        source_address: &str,
        destination_address: &str,
    ) -> Result<QuoteResponse> {
        let request = QuoteRequest {
            sell_asset: "ZEC.ZEC".to_string(),
            buy_asset: "BASE.ETH".to_string(),
            sell_amount: zec_amount.to_string(),
            source_address: source_address.to_string(),
            destination_address: destination_address.to_string(),
            slippage: Some(3.0),
            providers: None,
            affiliate: None,
            affiliate_fee: None,
            allow_smart_contract_sender: None,
            allow_smart_contract_receiver: None,
            disable_security_checks: None,
            include_tx: Some(true),
            cf_boost: None,
        };

        self.get_quote(request).await
    }

    pub async fn swap_zec_to_weth(
        &self,
        zec_amount: &str,
        source_address: &str,
        destination_address: &str,
    ) -> Result<QuoteResponse> {
        // Get quote WITHOUT includeTx first
        let quote = self.get_zec_to_weth_quote(zec_amount, source_address, destination_address).await?;
        
        if quote.routes.is_empty() {
            return Err(Error::SwapKit("No routes found for ZEC to WETH swap".to_string()));
        }
        
        Ok(quote)
    }

    pub async fn get_weth_to_zec_quote(
        &self,
        weth_amount: &str,
        source_address: &str,
        destination_address: &str,
    ) -> Result<QuoteResponse> {
        let request = QuoteRequest {
            sell_asset: "BASE.ETH".to_string(),
            buy_asset: "ZEC.ZEC".to_string(),
            sell_amount: weth_amount.to_string(),
            source_address: source_address.to_string(),
            destination_address: destination_address.to_string(),
            slippage: Some(3.0),
            providers: None,
            affiliate: None,
            affiliate_fee: None,
            allow_smart_contract_sender: None,
            allow_smart_contract_receiver: None,
            disable_security_checks: None,
            include_tx: Some(true),
            cf_boost: None,
        };

        self.get_quote(request).await
    }

    pub async fn swap_weth_to_zec(
        &self,
        weth_amount: &str,
        source_address: &str,
        destination_address: &str,
    ) -> Result<QuoteResponse> {
        // Get quote for WETH → ZEC swap
        let quote = self.get_weth_to_zec_quote(weth_amount, source_address, destination_address).await?;
        
        if quote.routes.is_empty() {
            return Err(Error::SwapKit("No routes found for WETH to ZEC swap".to_string()));
        }
        
        Ok(quote)
    }
}