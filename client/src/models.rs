use bson::oid::ObjectId;
use bson::{DateTime as BsonDateTime, Bson};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

fn deserialize_datetime<'de, D>(deserializer: D) -> Result<BsonDateTime, D::Error>
where
    D: Deserializer<'de>,
{
    let bson = Bson::deserialize(deserializer)?;
    match bson {
        Bson::DateTime(dt) => Ok(dt),
        Bson::String(s) => {
            let parsed = chrono::DateTime::parse_from_rfc3339(&s)
                .map_err(serde::de::Error::custom)?
                .with_timezone(&chrono::Utc);
            Ok(BsonDateTime::from_chrono(parsed))
        },
        _ => Err(serde::de::Error::custom("Expected DateTime or valid ISO 8601 string")),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Intent {
    pub id: String,
    pub position_id: String,
    pub user_zcash_address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub near_deposit_address: Option<String>,
    pub amount: String,
    pub protocol: String,
    pub status: IntentStatus,
    #[serde(deserialize_with = "deserialize_datetime")]
    pub created_at: BsonDateTime,
    #[serde(deserialize_with = "deserialize_datetime")]
    pub updated_at: BsonDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swap_tx_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weth_received: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum IntentStatus {
    Pending,
    ZcashReceived,
    SwappingToWeth,
    DepositingToVault,
    Active,
    Withdrawing,
    SwappingToZec,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub id: String,
    pub intent_id: String,
    pub position_id_hash: String,
    pub amount_deposited: String,
    pub protocol: String,
    pub status: PositionStatus,
    #[serde(deserialize_with = "deserialize_datetime")]
    pub created_at: BsonDateTime,
    pub withdrawal_tx_hash: Option<String>,
    pub withdrawal_near_address: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PositionStatus {
    Active,
    Closed,
    Withdrawing,  
    Withdrawn, 
    Failed,   
}

impl fmt::Display for PositionStatus {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            PositionStatus::Active => write!(f, "Active"),
            PositionStatus::Closed => write!(f, "Closed"),
            PositionStatus::Withdrawing => write!(f, "Withdrawing"),
            PositionStatus::Withdrawn => write!(f, "Withdrawn"),
            PositionStatus::Failed => write!(f, "Failed"),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct CreateIntentRequest {
    pub amount: String,
    pub protocol: String,
    pub source_address: String,
    pub return_address: String,
}

#[derive(Debug, Serialize)]
pub struct CreateIntentResponse {
    pub intent_id: String,
    pub position_id: String,
    pub status: String,
    pub deposit_address: String,
}

#[derive(Debug, Serialize)]
pub struct IntentStatusResponse {
    pub intent_id: String,
    pub status: String,
    pub position: Option<PositionInfo>,
}

#[derive(Debug, Serialize)]
pub struct PositionInfo {
    pub position_id: String,
    pub amount_deposited: String,
    pub current_value: String,
    pub protocol: String,
}