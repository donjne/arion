use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zcash_address::ZcashAddress;

#[derive(Clone)]
pub struct ZcashClient {
    rpc_url: String,
    client: reqwest::Client,
    network: zcash_address::Network,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Transaction {
    pub txid: String,
    pub confirmations: u32,
    pub time: Option<u64>,
}

impl ZcashClient {
    pub fn new(
        rpc_url: String,
        _rpc_user: String,
        _rpc_password: String,
        testnet: bool,
    ) -> Result<Self> {
        use reqwest::header::{HeaderMap, HeaderValue, CONTENT_TYPE};
        
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        
        let client = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| Error::Zcash(format!("Failed to create HTTP client: {}", e)))?;
        
        let network = if testnet {
            zcash_address::Network::Test
        } else {
            zcash_address::Network::Main
        };
        
        Ok(Self {
            rpc_url,
            client,
            network,
        })
    }

    async fn rpc_call<T: serde::de::DeserializeOwned>(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<T> {
        let request_body = json!({
            "jsonrpc": "2.0",
            "id": "arion",
            "method": method,
            "params": params
        });
        
        let response = self.client
            .post(&self.rpc_url)
            .json(&request_body)
            .send()
            .await
            .map_err(|e| Error::Zcash(format!("RPC request failed: {}", e)))?;

        let status = response.status();
        
        if !status.is_success() {
            let error_text = response.text().await.unwrap_or_else(|_| "Unknown error".to_string());
            return Err(Error::Zcash(format!("RPC error: HTTP {} - {}", status, error_text)));
        }

        let response_text = response.text().await
            .map_err(|e| Error::Zcash(format!("Failed to read response: {}", e)))?;

        let json: serde_json::Value = serde_json::from_str(&response_text)
            .map_err(|e| Error::Zcash(format!("Failed to parse JSON: {}", e)))?;

        if let Some(error) = json.get("error") {
            if !error.is_null() {
                return Err(Error::Zcash(format!("RPC error: {:?}", error)));
            }
        }

        let result = json.get("result")
            .ok_or_else(|| Error::Zcash("No result in response".to_string()))?;

        serde_json::from_value(result.clone())
            .map_err(|e| Error::Zcash(format!("Failed to parse result: {}", e)))
    }

    /// Get transaction details
    pub async fn get_transaction(&self, txid: &str) -> Result<Transaction> {
        self.rpc_call("getrawtransaction", json!([txid, 1])).await
    }

    // Validate a Zcash address
    pub fn validate_address(&self, address: &str) -> Result<bool> {
        Ok(address.parse::<ZcashAddress>().is_ok())
    }
}