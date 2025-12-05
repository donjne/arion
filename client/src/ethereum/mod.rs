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
        use ethers::prelude::*;
        
        tracing::info!(
            "Closing position: {:?}, recipient: {:?}, min ETH out: {}",
            hex::encode(position_id),
            recipient,
            min_eth_out
        );

        // Get the current gas price
        let gas_price = self.provider
            .get_gas_price()
            .await
            .map_err(|e| Error::Ethereum(format!("Failed to get gas price: {}", e)))?;
        
        tracing::info!("Current gas price: {} gwei", gas_price.as_u64() as f64 / 1e9);
        
        // Estimate gas (add 20% buffer)
        let estimated_gas = self.vault
            .close_position(position_id, recipient, min_eth_out)
            .estimate_gas()
            .await
            .map_err(|e| {
                tracing::error!("Gas estimation failed: {:?}", e);
                Error::Ethereum(format!("Gas estimation failed: {}", e))
            })?;
        
        let gas_limit = estimated_gas * 120 / 100; // 20% buffer
        
        tracing::info!(
            "Estimated gas: {}, using limit: {}",
            estimated_gas,
            gas_limit
        );

        // Build the transaction call and store it
        let tx_request = self.vault
            .close_position(position_id, recipient, min_eth_out)
            .gas(gas_limit)
            .gas_price(gas_price);
        
        // Send transaction
        let pending_tx = tx_request
            .send()
            .await
            .map_err(|e| {
                tracing::error!("Transaction send failed: {:?}", e);
                Error::Ethereum(format!("Close position send failed: {}", e))
            })?;
        
        let tx_hash = pending_tx.tx_hash();
        tracing::info!("Transaction sent: {:?}", tx_hash);
        tracing::info!("Waiting for confirmation...");
        
        // Wait for confirmation
        let receipt = pending_tx
            .confirmations(1)
            .await
            .map_err(|e| {
                tracing::error!("Transaction confirmation failed: {:?}", e);
                Error::Ethereum(format!("Transaction confirmation failed: {}", e))
            })?
            .ok_or_else(|| {
                tracing::error!("No receipt returned");
                Error::Ethereum("No receipt".to_string())
            })?;

        // Check transaction status
        if receipt.status != Some(1.into()) {
            tracing::error!("Transaction reverted!");
            tracing::error!("Gas used: {:?}", receipt.gas_used);
            return Err(Error::Ethereum("Transaction reverted".to_string()));
        }

        tracing::info!("Position closed! Tx: {:?}", receipt.transaction_hash);
        tracing::info!("Gas used: {:?}", receipt.gas_used);
        tracing::info!("Block: {:?}", receipt.block_number);

        // Parse PositionClosed event
        let event_signature = ethers::utils::keccak256("PositionClosed(bytes32,uint256,uint256)");
        
        let event_log = receipt.logs.iter()
            .find(|log| !log.topics.is_empty() && log.topics[0].as_bytes() == event_signature)
            .ok_or_else(|| {
                tracing::error!("PositionClosed event not found in {} logs", receipt.logs.len());
                for (i, log) in receipt.logs.iter().enumerate() {
                    tracing::debug!("Log {}: address={:?}, topics={:?}", i, log.address, log.topics);
                }
                Error::Ethereum("PositionClosed event not found".to_string())
            })?;

        // Decode event data
        let data = &event_log.data;
        if data.len() < 64 {
            return Err(Error::Ethereum(format!("Invalid event data length: {}", data.len())));
        }
        
        let weth_withdrawn = U256::from_big_endian(&data[0..32]);
        let eth_returned = U256::from_big_endian(&data[32..64]);

        tracing::info!("WETH withdrawn: {}, ETH returned: {}", weth_withdrawn, eth_returned);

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

    pub async fn send_eth(
        &self,
        to_address: &str,
        amount_wei: u128,
    ) -> Result<String> {
        use ethers::prelude::*;
        
        let to: Address = to_address.parse()
            .map_err(|e| Error::Ethereum(format!("Invalid address: {}", e)))?;
        
        tracing::info!("Sending {} wei ETH to {}", amount_wei, to_address);

        // Build transaction request
        let tx = TransactionRequest::new()
            .to(to)
            .value(U256::from(amount_wei))
            .from(self.wallet.address())
            .chain_id(self.chain_id);

        // Get nonce
        let nonce = self.provider
            .get_transaction_count(self.wallet.address(), None)
            .await
            .map_err(|e| Error::Ethereum(format!("Failed to get nonce: {}", e)))?;

        // Get gas price
        let gas_price = self.provider
            .get_gas_price()
            .await
            .map_err(|e| Error::Ethereum(format!("Failed to get gas price: {}", e)))?;

        tracing::info!("Current gas price: {} gwei", gas_price.as_u64() as f64 / 1e9);

        // Estimate gas
        let estimated_gas = self.provider
            .estimate_gas(&tx.clone().into(), None)
            .await
            .unwrap_or(U256::from(21000)); // Standard ETH transfer gas

        let gas_limit = estimated_gas * 110 / 100; // 10% buffer for ETH transfers

        tracing::info!("Estimated gas: {}, using limit: {}", estimated_gas, gas_limit);

        // Build final transaction
        let tx = tx.nonce(nonce).gas_price(gas_price).gas(gas_limit);

        // Sign and send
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
        tracing::info!("Waiting for confirmation...");

        // Wait for confirmation
        let receipt = pending_tx
            .confirmations(1)
            .await
            .map_err(|e| {
                tracing::error!("Transaction confirmation failed: {:?}", e);
                Error::Ethereum(format!("Transaction confirmation failed: {}", e))
            })?
            .ok_or_else(|| {
                tracing::error!("No receipt returned");
                Error::Ethereum("No receipt".to_string())
            })?;

        // Check transaction status
        if receipt.status != Some(1.into()) {
            tracing::error!("ETH transfer reverted!");
            return Err(Error::Ethereum("Transaction reverted".to_string()));
        }

        tracing::info!("ETH transfer confirmed! Block: {:?}", receipt.block_number);

        Ok(tx_hash)
    }
}