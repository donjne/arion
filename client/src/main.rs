use actix_web::{middleware, web, App, HttpServer};
use actix_cors::Cors;
use dotenvy::dotenv;
use std::env;
use std::sync::Arc;
use tracing_subscriber;
use tracing::{info, error};

use client::{
    api::{self, AppState},
    db::MongoDb,
    ethereum::EthereumClient,
    orchestrator::Orchestrator,
    swapkit::SwapKitClient,
    near::NearOneClickClient,  
    zcash::ZcashClient,
};

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    dotenv().ok();
    
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"))
        )
        .init();

    tracing::info!("Starting Arion Private Intent Server...");

    let mongo_uri = env::var("MONGODB_URI").expect("MONGODB_URI must be set");
    let mongo_db = env::var("MONGODB_DB").unwrap_or_else(|_| "arion".to_string());
    
    let eth_rpc_url = env::var("ETHEREUM_RPC_URL").expect("ETHEREUM_RPC_URL must be set");
    let eth_private_key = env::var("ETHEREUM_PRIVATE_KEY").expect("ETHEREUM_PRIVATE_KEY must be set");
    let vault_address = env::var("VAULT_ADDRESS").expect("VAULT_ADDRESS must be set");
    let near_base_url = env::var("NEAR_BASE_URL").unwrap_or_else(|_| "https://1click.chaindefuser.com".to_string());
    let chain_id: u64 = env::var("CHAIN_ID")
        .unwrap_or_else(|_| "8453".to_string())  
        .parse()
        .expect("Invalid CHAIN_ID");

    let zcash_rpc_url = env::var("ZCASH_RPC_URL").expect("ZCASH_RPC_URL must be set");
    let zcash_testnet: bool = env::var("ZCASH_TESTNET")
        .unwrap_or_else(|_| "false".to_string())
        .parse()
        .unwrap_or(false);

    let swapkit_api_key = env::var("SWAPKIT_API_KEY").expect("SWAPKIT_API_KEY must be set");
    
    let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port = env::var("PORT").unwrap_or_else(|_| "8080".to_string());
    let bind_address = format!("{}:{}", host, port);

    tracing::info!("Connecting to MongoDB...");
    let db = MongoDb::new(&mongo_uri, &mongo_db)
        .await
        .expect("Failed to connect to MongoDB");

    tracing::info!("Initializing Ethereum client...");
    let eth_client = Arc::new(
        EthereumClient::new(&eth_rpc_url, &eth_private_key, &vault_address, chain_id)
            .await
            .expect("Failed to initialize Ethereum client"),
    );

    tracing::info!("Initializing Zcash client...");
    let zcash_client = ZcashClient::new(
        zcash_rpc_url,
        String::new(), 
        String::new(),  
        zcash_testnet,
    )
    .expect("Failed to initialize Zcash client");

    tracing::info!("Initializing SwapKit client...");
    let swapkit_client = SwapKitClient::new(swapkit_api_key);

    tracing::info!("Initializing NEAR 1Click client...");
    let near_client = NearOneClickClient::new(
        near_base_url,
        None
    );

    // Create orchestrator
    let orchestrator = Arc::new(Orchestrator::new(
        db.clone(),
        eth_client.clone(),
        zcash_client.clone(),
        near_client.clone(),
    ));

    // Start background orchestrator
    let orchestrator_handle = orchestrator.clone();
    tokio::spawn(async move {
        info!("Starting orchestrator background task...");
        if let Err(e) = orchestrator_handle.run().await {
            error!("Orchestrator error: {}", e);
        }
    });

    // Create app state
    let app_state = AppState {
        db: db.clone(),
        eth_client: eth_client.clone(),
        zcash_client: zcash_client.clone(),
        swapkit_client: swapkit_client.clone(),
        near_client: near_client.clone(),
        orchestrator: orchestrator.clone(),
    };

    tracing::info!("Server ready on {}", bind_address);
    tracing::info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    tracing::info!("   Arion - Privacy-Preserving DeFi");
    tracing::info!("   Network: {}", if zcash_testnet { "Testnet" } else { "Mainnet" });
    tracing::info!("   Chain ID: {}", chain_id);
    tracing::info!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");

    // Start HTTP server
    HttpServer::new(move || {
        let cors = Cors::default()
            .allowed_origin("https://arion.uno")
            .allowed_origin("https://www.arion.uno")
            .allowed_origin("http://localhost:3000")  
            .allowed_origin("http://127.0.0.1:3000")  
            .allowed_methods(vec!["GET", "POST", "PUT", "DELETE", "OPTIONS"])
            .allowed_headers(vec![
                actix_web::http::header::AUTHORIZATION,
                actix_web::http::header::ACCEPT,
                actix_web::http::header::CONTENT_TYPE,
            ])
            .max_age(3600);

        App::new()
            .app_data(web::Data::new(app_state.clone()))
            .wrap(middleware::Logger::default())
            .wrap(cors)
            .configure(api::configure)
    })
    .bind(&bind_address)?
    .run()
    .await
}