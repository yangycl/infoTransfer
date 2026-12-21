use anyhow::{Context, bail};
use reqwest::{Client, Method, RequestBuilder};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Room {
	pub id: Uuid,
	pub name: Option<String>,
	pub created_at: String,
	pub created_by: Uuid,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RoomMember {
	pub room_id: Uuid,
	pub user_id: Uuid,
	pub joined_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Message {
	pub id: Uuid,
	pub room_id: Uuid,
	pub sender_id: Uuid,
	pub content: String,
	pub created_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProfileInviteRelations {
	pub id: Uuid,
	pub invited_by: Option<Uuid>,
	pub invited_users: Vec<Uuid>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProfileSummary {
	pub id: Uuid,
	pub username: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PendingFriendInvite {
	pub inviter_id: Uuid,
	pub username: String,
}

#[derive(Clone)]
pub struct ChatApi {
	rest_url: String,
	anon_key: String,
	access_token: String,
	client: Client,
}

impl ChatApi {
	pub fn new(project_url: String, anon_key: String, access_token: String) -> Self {
		Self {
			rest_url: format!("{}/rest/v1", project_url.trim_end_matches('/')),
			anon_key,
			access_token,
			client: Client::new(),
		}
	}

	pub fn set_access_token(&mut self, access_token: String) {
		self.access_token = access_token;
	}

	fn request(&self, method: Method, endpoint: &str) -> RequestBuilder {
		self.client
			.request(method, format!("{}/{}", self.rest_url, endpoint))
			.header("apikey", &self.anon_key)
			.bearer_auth(&self.access_token)
	}

	fn json_request<T: Serialize>(
		&self,
		method: Method,
		endpoint: &str,
		body: &T,
	) -> anyhow::Result<RequestBuilder> {
		Ok(self
			.request(method, endpoint)
			.header(reqwest::header::CONTENT_TYPE, "application/json")
			.body(serde_json::to_vec(body)?))
	}

	async fn send<T: DeserializeOwned>(&self, request: RequestBuilder) -> anyhow::Result<T> {
		let response = request
			.send()
			.await
			.context("failed to send Supabase request")?;
		let status = response.status();
		let body = response
			.text()
			.await
			.context("failed to read Supabase response")?;

		if !status.is_success() {
			let message = serde_json::from_str::<Value>(&body)
				.ok()
				.and_then(|value| {
					["message", "details", "hint", "code"]
						.iter()
						.find_map(|key| value.get(*key).and_then(Value::as_str))
						.map(str::to_owned)
				})
				.unwrap_or(body);
			bail!("Supabase request failed ({status}): {message}");
		}

		if body.trim().is_empty() {
			return serde_json::from_str("null").context("failed to parse empty response");
		}

		serde_json::from_str(&body).context("Supabase returned invalid JSON")
	}

	pub async fn create_room(
		&self,
		creator_id: Uuid,
		name: Option<&str>,
	) -> anyhow::Result<Room> {
		let request = self
			.json_request(
				Method::POST,
				"rooms",
				&json!({ "name": name, "created_by": creator_id }),
			)?
			.header("Prefer", "return=representation");
		let mut rooms: Vec<Room> = self.send(request).await?;
		rooms
			.pop()
			.context("Supabase did not return the created room")
	}

	pub async fn list_rooms(&self) -> anyhow::Result<Vec<Room>> {
		self.send(self.request(Method::GET, "rooms").query(&[
			("select", "id,name,created_at,created_by"),
			("order", "created_at.desc"),
		]))
		.await
	}

	pub async fn rename_room(&self, room_id: Uuid, name: &str) -> anyhow::Result<Room> {
		let room_filter = format!("eq.{room_id}");
		let request = self
			.json_request(Method::PATCH, "rooms", &json!({ "name": name }))?
			.query(&[("id", room_filter.as_str())])
			.header("Prefer", "return=representation");
		let mut rooms: Vec<Room> = self.send(request).await?;
		rooms
			.pop()
			.context("room was not found or the user cannot update it")
	}

	pub async fn delete_room(&self, room_id: Uuid) -> anyhow::Result<()> {
		let room_filter = format!("eq.{room_id}");
		let request = self
			.request(Method::DELETE, "rooms")
			.query(&[("id", room_filter.as_str())])
			.header("Prefer", "return=representation");
		let deleted_rooms: Vec<Room> = self.send(request).await?;
		if deleted_rooms.is_empty() {
			bail!("room was not found or the user cannot delete it");
		}
		Ok(())
	}

	pub async fn add_room_member(
		&self,
		room_id: Uuid,
		user_id: Uuid,
	) -> anyhow::Result<RoomMember> {
		let request = self
			.json_request(
				Method::POST,
				"room_members",
				&json!({ "room_id": room_id, "user_id": user_id }),
			)?
			.header("Prefer", "return=representation");
		let mut members: Vec<RoomMember> = self.send(request).await?;
		members
			.pop()
			.context("Supabase did not return the created room membership")
	}

	pub async fn list_room_members(&self, room_id: Uuid) -> anyhow::Result<Vec<RoomMember>> {
		let room_filter = format!("eq.{room_id}");
		self.send(
			self.request(Method::GET, "room_members")
				.query(&[("select", "room_id,user_id,joined_at"), ("room_id", &room_filter)]),
		)
		.await
	}

	pub async fn send_message(
		&self,
		room_id: Uuid,
		sender_id: Uuid,
		content: &str,
	) -> anyhow::Result<Message> {
		let request = self
			.json_request(
				Method::POST,
				"messages",
				&json!({
					"room_id": room_id,
					"sender_id": sender_id,
					"content": content,
				}),
			)?
			.header("Prefer", "return=representation");
		let mut messages: Vec<Message> = self.send(request).await?;
		messages
			.pop()
			.context("Supabase did not return the created message")
	}

	pub async fn list_messages(
		&self,
		room_id: Uuid,
		limit: u16,
	) -> anyhow::Result<Vec<Message>> {
		let room_filter = format!("eq.{room_id}");
		let limit = limit.to_string();
		let mut messages: Vec<Message> = self
			.send(self.request(Method::GET, "messages").query(&[
				("select", "id,room_id,sender_id,content,created_at"),
				("room_id", room_filter.as_str()),
				("order", "created_at.desc"),
				("limit", limit.as_str()),
			]))
			.await?;
		messages.reverse();
		Ok(messages)
	}

	pub async fn send_friend_invite(&self, invitee_id: Uuid) -> anyhow::Result<()> {
		let request = self.json_request(
			Method::POST,
			"rpc/send_friend_invite",
			&json!({ "p_invitee_id": invitee_id }),
		)?;
		let _: Value = self.send(request).await?;
		Ok(())
	}

	pub async fn get_my_invite_relations(&self) -> anyhow::Result<ProfileInviteRelations> {
		let request = self.json_request(Method::POST, "rpc/get_my_invite_relations", &json!({}))?;
		let mut relations: Vec<ProfileInviteRelations> = self.send(request).await?;
		relations
			.pop()
			.context("the authenticated user's profile was not found")
	}

	pub async fn list_my_invitees(&self) -> anyhow::Result<Vec<ProfileSummary>> {
		self.send(self.json_request(Method::POST, "rpc/list_my_invitees", &json!({}))?)
			.await
	}

	pub async fn search_profiles(&self, query: &str) -> anyhow::Result<Vec<ProfileSummary>> {
		let username_filter = format!("ilike.*{}*", query.trim());
		self.send(self.request(Method::GET, "profiles").query(&[
			("select", "id,username"),
			("username", username_filter.as_str()),
			("order", "username.asc"),
			("limit", "20"),
		]))
		.await
	}

	pub async fn list_pending_friend_invites(&self) -> anyhow::Result<Vec<PendingFriendInvite>> {
		self.send(
			self.json_request(
				Method::POST,
				"rpc/list_my_pending_friend_invites",
				&json!({}),
			)?,
		)
		.await
	}

	pub async fn accept_my_friend_invite(&self) -> anyhow::Result<Uuid> {
		self.send(
			self.json_request(Method::POST, "rpc/accept_my_friend_invite", &json!({}))?,
		)
		.await
	}
}
