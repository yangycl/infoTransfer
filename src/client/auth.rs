use anyhow::{Context, bail};
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{Value, json};

#[derive(Clone)]
pub struct SupabaseAuthClient {
    url: String,
    anon_key: String,
    client: Client,
}

#[allow(non_camel_case_types)]
pub type supabaseAuthClient = SupabaseAuthClient;

impl SupabaseAuthClient {
    pub fn new(url: String, anon_key: String) -> Self {
        Self {
            url: url.trim_end_matches('/').to_owned(),
            anon_key,
            client: Client::new(),
        }
    }

    fn auth_request(&self, method: Method, endpoint: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}/auth/v1/{endpoint}", self.url))
            .header("apikey", &self.anon_key)
    }

    fn json_request(
        &self,
        method: Method,
        endpoint: &str,
        body: Value,
    ) -> anyhow::Result<RequestBuilder> {
        Ok(self
            .auth_request(method, endpoint)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(&body)?))
    }

    async fn send_json(&self, request: RequestBuilder) -> anyhow::Result<Value> {
        let response = request
            .send()
            .await
            .context("failed to send Supabase Auth request")?;
        let status = response.status();
        let body = response
            .text()
            .await
            .context("failed to read Supabase Auth response")?;

        if !status.is_success() {
            let message = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|value| {
                    ["msg", "message", "error_description", "error"]
                        .iter()
                        .find_map(|key| value.get(*key).and_then(Value::as_str))
                        .map(str::to_owned)
                })
                .unwrap_or(body);
            bail!("Supabase Auth request failed ({status}): {message}");
        }

        if body.trim().is_empty() {
            return Ok(Value::Null);
        }

        serde_json::from_str(&body).context("Supabase Auth returned invalid JSON")
    }

    pub async fn sign_up(&self, email: &str, password: &str) -> anyhow::Result<Value> {
        let request = self.json_request(
            Method::POST,
            "signup",
            json!({ "email": email, "password": password }),
        )?;
        self.send_json(request).await
    }

    pub async fn sign_in_with_password(
        &self,
        email: &str,
        password: &str,
    ) -> anyhow::Result<Value> {
        let request = self
            .json_request(
                Method::POST,
                "token",
                json!({ "email": email, "password": password }),
            )?
            .query(&[("grant_type", "password")]);
        self.send_json(request).await
    }

    pub async fn sign_in_with_otp(
        &self,
        email: &str,
        should_create_user: bool,
        redirect_to: Option<&str>,
    ) -> anyhow::Result<Value> {
        let mut request = self.json_request(
            Method::POST,
            "otp",
            json!({
                "email": email,
                "create_user": should_create_user,
            }),
        )?;
        if let Some(redirect_to) = redirect_to {
            request = request.query(&[("redirect_to", redirect_to)]);
        }
        self.send_json(request).await
    }

    pub async fn verify_email_otp(&self, email: &str, token: &str) -> anyhow::Result<Value> {
        let request = self.json_request(
            Method::POST,
            "verify",
            json!({ "email": email, "token": token, "type": "signup" }),
        )?;
        self.send_json(request).await
    }

    pub async fn resend_signup_confirmation(
        &self,
        email: &str,
        redirect_to: Option<&str>,
    ) -> anyhow::Result<Value> {
        let mut request = self.json_request(
            Method::POST,
            "resend",
            json!({ "email": email, "type": "signup" }),
        )?;
        if let Some(redirect_to) = redirect_to {
            request = request.query(&[("redirect_to", redirect_to)]);
        }
        self.send_json(request).await
    }

    pub async fn refresh_session(&self, refresh_token: &str) -> anyhow::Result<Value> {
        let request = self
            .json_request(
                Method::POST,
                "token",
                json!({ "refresh_token": refresh_token }),
            )?
            .query(&[("grant_type", "refresh_token")]);
        self.send_json(request).await
    }

    pub async fn sign_out(&self, access_token: &str) -> anyhow::Result<Value> {
        self.send_json(
            self.auth_request(Method::POST, "logout")
                .bearer_auth(access_token),
        )
        .await
    }

    pub async fn get_user(&self, access_token: &str) -> anyhow::Result<Value> {
        self.send_json(
            self.auth_request(Method::GET, "user")
                .bearer_auth(access_token),
        )
        .await
    }

    pub async fn update_user(
        &self,
        access_token: &str,
        attributes: &Value,
    ) -> anyhow::Result<Value> {
        let mut request = self.json_request(Method::PUT, "user", attributes.clone())?;
        request = request.bearer_auth(access_token);
        self.send_json(request).await
    }

    pub async fn update_password(
        &self,
        access_token: &str,
        new_password: &str,
    ) -> anyhow::Result<Value> {
        self.update_user(access_token, &json!({ "password": new_password }))
            .await
    }

    pub async fn reset_password_for_email(
        &self,
        email: &str,
        redirect_to: Option<&str>,
    ) -> anyhow::Result<Value> {
        let mut request = self.json_request(Method::POST, "recover", json!({ "email": email }))?;
        if let Some(redirect_to) = redirect_to {
            request = request.query(&[("redirect_to", redirect_to)]);
        }
        self.send_json(request).await
    }
}
