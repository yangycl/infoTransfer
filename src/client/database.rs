pub struct supabaseDatabaseClient {
    url: String,
    anon_key: String,
}

impl supabaseDatabaseClient {
    pub fn new(url: String, anon_key: String) -> Self {
        supabaseDatabaseClient { url, anon_key }
    }

    fn get_url(&self) -> &str {
        &self.url
    }

    fn get_anon_key(&self) -> &str {
        &self.anon_key
    }

    /*
    table select
    GET /rest/v1/profiles?select=id,username,avatar_url HTTP/1.1
    Host: YOUR_PROJECT.supabase.co
    apikey: YOUR_ANON_KEY
    Authorization: Bearer USER_ACCESS_TOKEN
    */

    fn select(&self, table: &str, columns: &str) -> Result<String, Box<dyn std::error::Error>> {
        let client = reqwest::blocking::Client::new();
        let url = format!("{}/rest/v1/{}?select={}", self.url, table, columns);
        let response = client
            .get(&url)
            .header("apikey", self.anon_key.clone())
            .header("Authorization", format!("Bearer {}", self.anon_key))
            .send()?;

        if response.status().is_success() {
            let body = response.text()?;
            Ok(body)
        } else {
            Err(format!("Request failed with status: {}", response.status()).into())
        }
    }

    /* table update
    PATCH /rest/v1/profiles?id=eq.UUID HTTP/1.1
    Host: YOUR_PROJECT.supabase.co
    apikey: YOUR_ANON_KEY
    Authorization: Bearer USER_ACCESS_TOKEN
    Content-Type: application/json
    Prefer: return=representation

    {
    "username": "alice_new"
    }
    */

    fn update(&self, table: &str, id: &str, data: &str) -> Result<String, Box<dyn std::error::Error>> {
        let client = reqwest::blocking::Client::new();
        let url = format!("{}/rest/v1/{}?id=eq.{}", self.url, table, id);
        let response = client
            .patch(&url)
            .header("apikey", self.anon_key.clone())
            .header("Authorization", format!("Bearer {}", self.anon_key))
            .header("Content-Type", "application/json")
            .header("Prefer", "return=representation")
            .body(data.to_string())
            .send()?;

        if response.status().is_success() {
            let body = response.text()?;
            Ok(body)
        } else {
            Err(format!("Request failed with status: {}", response.status()).into())
        }
    }
}