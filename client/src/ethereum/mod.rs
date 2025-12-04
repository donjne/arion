use ethers::prelude::*;
use std::sync::Arc;
use ethers::types::transaction::eip2718::TypedTransaction;
use crate::{contracts::PrivateVault, Error, Result};
use crate::contracts::private_vault::{PositionCreatedFilter, PositionClosedFilter};

use tracing::info;

pub struct EthereumClient {
    provider: Provider<Http>,
    pub wallet: LocalWallet,  
    vault: PrivateVault<SignerMiddleware<Provider<Http>, LocalWallet>>,
    chain_id: u64,
}

impl EthereumClient {
    pub async fn new(
        rpc_url: &str,
        private_key: &str,
        vault_address: &str,
        chain_id: u64,
    ) -> Result<Self> {
        let provider = Provider::<Http>::try_from(rpc_url)
            .map_err(|e| Error::Ethereum(format!("Provider error: {}", e)))?;

        let wallet: LocalWallet = private_key
            .parse::<LocalWallet>()
            .map_err(|e| Error::Ethereum(format!("Invalid private key: {}", e)))?
            .with_chain_id(chain_id);

        let client = SignerMiddleware::new(provider.clone(), wallet.clone());
        let client = Arc::new(client);

        let vault_address: Address = vault_address
            .parse()
            .map_err(|e| Error::Ethereum(format!("Invalid vault address: {}", e)))?;

        let vault = PrivateVault::new(vault_address, client);

        Ok(Self {
            provider,
            wallet,
            vault,
            chain_id,
        })
    }

    pub async fn create_position(
        &self,
        position_id: [u8; 32],
        eth_amount_wei: u128,
    ) -> Result<(U256, U256)> {
        use ethers::prelude::*;
        
        tracing::info!(
            "Creating position: {:?}, amount: {} wei",
            hex::encode(position_id),
            eth_amount_wei
        );

        let eth_value = U256::from(eth_amount_wei);
        let min_weth_out = (eth_value * U256::from(995)) / U256::from(1000);

        tracing::info!("Min WETH out with 0.5% slippage: {}", min_weth_out);

        // Get gas price for legacy transaction
        let gas_price = self.provider
            .get_gas_price()
            .await
            .map_err(|e| Error::Ethereum(format!("Failed to get gas price: {}", e)))?;
        
        // Create transaction request
        let tx_request = self.vault
            .create_position(position_id, min_weth_out)
            .value(eth_value)
            .gas_price(gas_price) 
            .gas(500000u64); 
        
        tracing::info!("Sending transaction with gas price: {}", gas_price);

        let pending_tx = tx_request
            .send()
            .await
            .map_err(|e| {
                tracing::error!("Transaction failed: {:?}", e);
                Error::Ethereum(format!("Create position failed: {}", e))
            })?;
        
        tracing::info!("Transaction sent: {:?}, waiting for confirmation...", pending_tx.tx_hash());
        
        let receipt = pending_tx
            .await
            .map_err(|e| Error::Ethereum(format!("Transaction confirmation failed: {}", e)))?
            .ok_or_else(|| Error::Ethereum("No receipt".to_string()))?;

        // Check status
        if receipt.status != Some(1.into()) {
            return Err(Error::Ethereum("Transaction reverted".to_string()));
        }

        tracing::info!("Position created! Tx: {:?}", receipt.transaction_hash);

        // Parse event...
        let event_signature = ethers::utils::keccak256("PositionCreated(bytes32,uint256,uint256,uint256)");
        
        let event_log = receipt.logs.iter()
            .find(|log| !log.topics.is_empty() && log.topics[0].as_bytes() == event_signature)
            .ok_or_else(|| Error::Ethereum("PositionCreated event not found".to_string()))?;

        let data = &event_log.data;
        if data.len() < 96 {
            return Err(Error::Ethereum(format!("Invalid event data length: {}", data.len())));
        }
        
        let weth_amount = U256::from_big_endian(&data[32..64]);
        let aweth_amount = U256::from_big_endian(&data[64..96]);

        tracing::info!("WETH amount: {}, aWETH amount: {}", weth_amount, aweth_amount);

        Ok((weth_amount, aweth_amount))
    }

    pub async fn close_position(
        &self,
        position_id: [u8; 32],
        recipient: Address,
        min_eth_out: U256,
    ) -> Result<U256> {
        tracing::info!(
            "Closing position: {:?}, recipient: {:?}",
            hex::encode(position_id),
            recipient
        );

        let tx = self.vault
            .close_position(position_id, recipient, min_eth_out)
            .send()
            .await
            .map_err(|e| Error::Ethereum(format!("Close position failed: {}", e)))?
            .await
            .map_err(|e| Error::Ethereum(format!("Transaction failed: {}", e)))?
            .ok_or_else(|| Error::Ethereum("No receipt".to_string()))?;

        tracing::info!("Position closed! Tx: {:?}", tx.transaction_hash);

        // Parse PositionClosed event
        // Event signature: PositionClosed(bytes32 indexed positionId, uint256 wethWithdrawn, uint256 ethReturned)
        let event_signature = ethers::utils::keccak256("PositionClosed(bytes32,uint256,uint256)");
        
        let event_log = tx.logs.iter()
            .find(|log| !log.topics.is_empty() && log.topics[0].as_bytes() == event_signature)
            .ok_or_else(|| Error::Ethereum("PositionClosed event not found".to_string()))?;

        // Decode event data
        // Data contains: wethWithdrawn (32 bytes), ethReturned (32 bytes)
        let data = &event_log.data;
        if data.len() < 64 {
            return Err(Error::Ethereum("Invalid event data length".to_string()));
        }
        
        let eth_returned = U256::from_big_endian(&data[32..64]);

        tracing::info!("ETH returned: {}", eth_returned);

        Ok(eth_returned)
    }

    pub async fn get_position(
        &self,
        position_id: [u8; 32],
    ) -> Result<(U256, U256, U256, U256, bool)> {
        let position = self.vault.positions(position_id)
            .call()
            .await
            .map_err(|e| Error::Ethereum(format!("Get position failed: {}", e)))?;

        Ok(position)
    }

    pub async fn get_position_value(&self, position_id: [u8; 32]) -> Result<U256> {
        let value = self.vault.get_position_value(position_id)
            .call()
            .await
            .map_err(|e| Error::Ethereum(format!("Get value failed: {}", e)))?;

        Ok(value)
    }

    /// Send native ETH to an address
    pub async fn send_eth(
        &self,
        to_address: &str,
        amount_wei: u128,
    ) -> Result<String> {
        use ethers::prelude::*;
        
        let to: Address = to_address.parse()
            .map_err(|e| Error::Ethereum(format!("Invalid address: {}", e)))?;
        
        tracing::info!("Sending {} wei ETH to {}", amount_wei, to_address);

        let tx = TransactionRequest::new()
            .to(to)
            .value(U256::from(amount_wei))
            .from(self.wallet.address())
            .chain_id(self.chain_id);

        let nonce = self.provider
            .get_transaction_count(self.wallet.address(), None)
            .await
            .map_err(|e| Error::Ethereum(format!("Failed to get nonce: {}", e)))?;

        let gas_price = self.provider
            .get_gas_price()
            .await
            .map_err(|e| Error::Ethereum(format!("Failed to get gas price: {}", e)))?;

        let gas_limit = self.provider
            .estimate_gas(&tx.clone().into(), None)
            .await
            .unwrap_or(U256::from(21000)); // Standard ETH transfer gas

        let tx = tx.nonce(nonce).gas_price(gas_price).gas(gas_limit);

        let tx_typed: TypedTransaction = tx.into();
        let signature = self.wallet
            .sign_transaction(&tx_typed)
            .await
            .map_err(|e| Error::Ethereum(format!("Failed to sign: {}", e)))?;

        let signed_tx = tx_typed.rlp_signed(&signature);

        let pending_tx = self.provider
            .send_raw_transaction(signed_tx)
            .await
            .map_err(|e| Error::Ethereum(format!("Failed to send ETH: {}", e)))?;

        let tx_hash = format!("{:?}", pending_tx.tx_hash());
        
        tracing::info!("ETH sent! Transaction hash: {}", tx_hash);

        Ok(tx_hash)
    }
}