use mongodb::{Client, Database, Collection};
use chrono::Utc;
use crate::{models::*, Error, Result};
use bson::doc;

#[derive(Clone)]
pub struct MongoDb {
    db: Database,
}

impl MongoDb {
    pub async fn new(uri: &str, db_name: &str) -> Result<Self> {
        let client = Client::with_uri_str(uri)
            .await
            .map_err(|e| Error::Database(e.to_string()))?;
        
        let db = client.database(db_name);
        
        Ok(Self { db })
    }
    
    pub fn intents(&self) -> Collection<Intent> {
        self.db.collection("intents")
    }
    
    pub fn positions(&self) -> Collection<Position> {
        self.db.collection("positions")
    }
    
    pub async fn create_intent(&self, intent: &Intent) -> Result<()> {
        self.intents()
            .insert_one(intent, None)
            .await
            .map_err(|e| Error::Database(e.to_string()))?;
        Ok(())
    }
    
    pub async fn get_intent(&self, id: &str) -> Result<Intent> {
        use mongodb::bson::doc;
        
        let intent = self.intents()
            .find_one(doc! { "id": id }, None)
            .await
            .map_err(|e| Error::Database(e.to_string()))?
            .ok_or_else(|| Error::NotFound(format!("Intent {} not found", id)))?;
        
        Ok(intent)
    }
    
    pub async fn update_intent_status(&self, id: &str, status: IntentStatus) -> Result<()> {
        use mongodb::bson::doc;
        
        self.intents()
            .update_one(
                doc! { "id": id },
                doc! { "$set": { "status": mongodb::bson::to_bson(&status).unwrap(), "updated_at": Utc::now() } },
                None
            )
            .await
            .map_err(|e| Error::Database(e.to_string()))?;
        
        Ok(())
    }
    
    pub async fn create_position(&self, position: &Position) -> Result<()> {
        self.positions()
            .insert_one(position, None)
            .await
            .map_err(|e| Error::Database(e.to_string()))?;
        Ok(())
    }
    
    pub async fn get_position_by_intent(&self, intent_id: &str) -> Result<Option<Position>> {
        use mongodb::bson::doc;
        
        let position = self.positions()
            .find_one(doc! { "intent_id": intent_id }, None)
            .await
            .map_err(|e| Error::Database(e.to_string()))?;
        
        Ok(position)
    }

    pub async fn update_position_status(
        &self,
        position_id: &str,
        status: PositionStatus,
    ) -> Result<()> {
        self.db.collection::<Position>("positions")
            .update_one(
                doc! { "id": position_id },
                doc! { "$set": { "status": status.to_string() } },
                None,
            )
            .await
            .map_err(|e| Error::Database(format!("Failed to update position status: {}", e)))?;
        
        Ok(())
    }

    pub async fn get_positions_by_status(
        &self,
        status: PositionStatus,
    ) -> Result<Vec<Position>> {
        let mut cursor = self.db.collection::<Position>("positions")
            .find(doc! { "status": status.to_string() }, None)
            .await
            .map_err(|e| Error::Database(format!("Failed to query positions: {}", e)))?;

        let mut positions = Vec::new();
        while cursor.advance().await.map_err(|e| Error::Database(e.to_string()))? {
            let position = cursor
                .deserialize_current()
                .map_err(|e| Error::Database(e.to_string()))?;
            positions.push(position);
        }

        Ok(positions)
    }

    pub async fn get_position(&self, position_id: &str) -> Result<Position> {
        self.db.collection::<Position>("positions")
            .find_one(doc! { "id": position_id }, None)
            .await
            .map_err(|e| Error::Database(format!("Failed to get position: {}", e)))?
            .ok_or_else(|| Error::NotFound(format!("Position {} not found", position_id)))
    }

    pub async fn update_position_withdrawal_tx(
        &self,
        position_id: &str,
        tx_hash: &str,
        status: PositionStatus,
    ) -> Result<()> {
        self.db.collection::<Position>("positions")
            .update_one(
                doc! { "id": position_id },
                doc! { 
                    "$set": { 
                        "withdrawal_tx_hash": tx_hash,
                        "status": status.to_string()
                    } 
                },
                None,
            )
            .await
            .map_err(|e| Error::Database(format!("Failed to update position: {}", e)))?;
        
        Ok(())
    }

    pub async fn update_intent_near_deposit(
        &self,
        intent_id: &str,
        deposit_address: &str,
    ) -> Result<()> {
        use mongodb::bson::doc;

        self.intents()
            .update_one(
                doc! { "id": intent_id },
                doc! {
                    "$set": {
                        "near_deposit_address": deposit_address,
                        "updated_at": chrono::Utc::now()
                    }
                },
                None,
            )
            .await
            .map_err(|e| Error::Database(e.to_string()))?;

        Ok(())
    }

    pub async fn update_position_near_withdrawal(
        &self,
        position_id: &str,
        near_deposit_address: &str,
    ) -> Result<()> {
        use mongodb::bson::doc;

        self.positions()
            .update_one(
                doc! { "id": position_id },
                doc! {
                    "$set": {
                        "withdrawal_near_address": near_deposit_address,
                        "updated_at": chrono::Utc::now()
                    }
                },
                None,
            )
            .await
            .map_err(|e| Error::Database(e.to_string()))?;

        Ok(())
    }

    pub async fn get_positions(&self) -> Result<Vec<Position>> {
        let collection: mongodb::Collection<Position> = self.db.collection("positions");
        
        let mut cursor = collection
            .find(None, None)
            .await
            .map_err(|e| Error::Database(e.to_string()))?;
        
        let mut positions = Vec::new();
        
        use futures::TryStreamExt;
        while let Some(position) = cursor.try_next().await.map_err(|e| Error::Database(e.to_string()))? {
            positions.push(position);
        }
        
        Ok(positions)
    }

    pub async fn get_intents(&self) -> Result<Vec<Intent>> {
        let collection: mongodb::Collection<Intent> = self.db.collection("intents");
        
        let mut cursor = collection
            .find(None, None)
            .await
            .map_err(|e| Error::Database(e.to_string()))?;
        
        let mut intents = Vec::new();
        while cursor.advance().await.map_err(|e| Error::Database(e.to_string()))? {
            let intent = cursor.deserialize_current().map_err(|e| Error::Database(e.to_string()))?;
            intents.push(intent);
        }
        
        Ok(intents)
    }

    pub async fn get_position_by_intent_id(&self, intent_id: &str) -> Result<Position> {
        use mongodb::bson::doc;
        
        let position = self.positions()
            .find_one(doc! { "intent_id": intent_id }, None)
            .await
            .map_err(|e| Error::Database(e.to_string()))?
            .ok_or_else(|| Error::NotFound(format!("Position with intent_id {} not found", intent_id)))?;
        
        Ok(position)
    }
}
