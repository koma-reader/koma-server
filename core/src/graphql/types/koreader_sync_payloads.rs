use async_graphql::SimpleObject;

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct KoSyncStatusPayload {
    pub is_logged_in: bool,
    pub server_address: Option<String>,
    pub username: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct KoSyncConnectPayload {
    pub client_mutation_id: Option<String>,
    pub status: KoSyncStatusPayload,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct LogoutKoSyncAccountPayload {
    pub client_mutation_id: Option<String>,
    pub status: KoSyncStatusPayload,
}
