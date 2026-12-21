use std::future::Future;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, ScrollArea, TextEdit};
use crate::chat::{
	ChatApi, Message, PendingFriendInvite, ProfileSummary, Room,
};
use crate::client::auth::SupabaseAuthClient;
use tokio::runtime::{Builder, Runtime};
use uuid::Uuid;

enum AppEvent {
	Login(Result<(ChatApi, Uuid, Vec<Room>, Vec<PendingFriendInvite>), String>),
	Registration(Result<(), String>),
	Dashboard {
		rooms: Result<Vec<Room>, String>,
		invites: Result<Vec<PendingFriendInvite>, String>,
	},
	Messages {
		room_id: Uuid,
		result: Result<Vec<Message>, String>,
	},
	Search(Result<Vec<ProfileSummary>, String>),
	InvitationSent(String),
	RoomCreated(Result<Room, String>),
	MessageSent(Result<Message, String>),
	InvitationAccepted {
		room_id: Uuid,
		rooms: Result<Vec<Room>, String>,
		messages: Result<Vec<Message>, String>,
		invites: Result<Vec<PendingFriendInvite>, String>,
	},
}

pub struct ChatApp {
	runtime: Arc<Runtime>,
	event_sender: Sender<AppEvent>,
	event_receiver: Receiver<AppEvent>,
	supabase_url: String,
	anon_key: String,
	email: String,
	password: String,
	user_id: Option<Uuid>,
	api: Option<ChatApi>,
	rooms: Vec<Room>,
	selected_room_id: Option<Uuid>,
	messages: Vec<Message>,
	pending_invites: Vec<PendingFriendInvite>,
	profile_query: String,
	profile_results: Vec<ProfileSummary>,
	room_name: String,
	message_draft: String,
	busy: bool,
	status: String,
	last_refresh: Instant,
}

impl ChatApp {
	pub fn new() -> Self {
		let runtime = Builder::new_multi_thread()
			.enable_all()
			.build()
			.expect("failed to create async runtime");
		let (event_sender, event_receiver) = mpsc::channel();

		Self {
			runtime: Arc::new(runtime),
			event_sender,
			event_receiver,
			supabase_url: std::env::var("SUPABASE_URL").unwrap_or_default(),
			anon_key: std::env::var("SUPABASE_ANON_KEY").unwrap_or_default(),
			email: String::new(),
			password: String::new(),
			user_id: None,
			api: None,
			rooms: Vec::new(),
			selected_room_id: None,
			messages: Vec::new(),
			pending_invites: Vec::new(),
			profile_query: String::new(),
			profile_results: Vec::new(),
			room_name: String::new(),
			message_draft: String::new(),
			busy: false,
			status: String::new(),
			last_refresh: Instant::now(),
		}
	}

	fn launch<F>(&mut self, task: F)
	where
		F: Future<Output = AppEvent> + Send + 'static,
	{
		if self.busy {
			return;
		}

		self.busy = true;
		let sender = self.event_sender.clone();
		self.runtime.spawn(async move {
			let _ = sender.send(task.await);
		});
	}

	fn start_login(&mut self) {
		if self.supabase_url.trim().is_empty() || self.anon_key.trim().is_empty() {
			self.status = "請輸入 Supabase URL 與 anon key。".to_owned();
			return;
		}
		if self.email.trim().is_empty() || self.password.is_empty() {
			self.status = "請輸入電子郵件和密碼。".to_owned();
			return;
		}

		let auth = SupabaseAuthClient::new(self.supabase_url.clone(), self.anon_key.clone());
		let project_url = self.supabase_url.clone();
		let anon_key = self.anon_key.clone();
		let email = self.email.trim().to_owned();
		let password = self.password.clone();
		self.status.clear();

		self.launch(async move {
			let result = async {
				let response = auth
					.sign_in_with_password(&email, &password)
					.await
					.map_err(|error| error.to_string())?;
				let access_token = response
					.get("access_token")
					.and_then(serde_json::Value::as_str)
					.ok_or_else(|| "登入回應沒有 access token，請先確認帳號信箱。".to_owned())?;
				let user_id = response
					.pointer("/user/id")
					.and_then(serde_json::Value::as_str)
					.and_then(|id| Uuid::parse_str(id).ok())
					.ok_or_else(|| "登入回應沒有有效的使用者 ID。".to_owned())?;

				let api = ChatApi::new(project_url, anon_key, access_token.to_owned());
				let (rooms, invites) = tokio::join!(
					api.list_rooms(),
					api.list_pending_friend_invites()
				);
				Ok::<_, String>((
					api,
					user_id,
					rooms.map_err(|error| error.to_string())?,
					invites.map_err(|error| error.to_string())?,
				))
			}
			.await;
			AppEvent::Login(result)
		});
	}

	fn start_registration(&mut self) {
		if self.supabase_url.trim().is_empty() || self.anon_key.trim().is_empty() {
			self.status = "請輸入 Supabase URL 與 anon key。".to_owned();
			return;
		}
		if self.email.trim().is_empty() || self.password.is_empty() {
			self.status = "請輸入電子郵件和密碼。".to_owned();
			return;
		}

		let auth = SupabaseAuthClient::new(self.supabase_url.clone(), self.anon_key.clone());
		let email = self.email.trim().to_owned();
		let password = self.password.clone();
		self.launch(async move {
			let result = auth
				.sign_up(&email, &password)
				.await
				.map(|_| ())
				.map_err(|error| error.to_string());
			AppEvent::Registration(result)
		});
	}

	fn refresh_dashboard(&mut self) {
		let Some(api) = self.api.clone() else {
			return;
		};
		self.last_refresh = Instant::now();
		self.launch(async move {
			let (rooms, invites) = tokio::join!(
				api.list_rooms(),
				api.list_pending_friend_invites()
			);
			AppEvent::Dashboard {
				rooms: rooms.map_err(|error| error.to_string()),
				invites: invites.map_err(|error| error.to_string()),
			}
		});
	}

	fn load_messages(&mut self, room_id: Uuid) {
		let Some(api) = self.api.clone() else {
			return;
		};
		self.selected_room_id = Some(room_id);
		self.messages.clear();
		self.launch(async move {
			AppEvent::Messages {
				room_id,
				result: api
					.list_messages(room_id, 100)
					.await
					.map_err(|error| error.to_string()),
			}
		});
	}

	fn handle_events(&mut self) {
		loop {
			match self.event_receiver.try_recv() {
				Ok(event) => {
					self.busy = false;
					self.handle_event(event);
				}
				Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
			}
		}
	}

	fn handle_event(&mut self, event: AppEvent) {
		match event {
			AppEvent::Login(Ok((api, user_id, rooms, invites))) => {
				self.user_id = Some(user_id);
				self.api = Some(api);
				self.rooms = rooms;
				self.pending_invites = invites;
				self.status = "登入成功。".to_owned();
				if let Some(room) = self.rooms.first() {
					self.load_messages(room.id);
				}
			}
			AppEvent::Login(Err(error)) => self.status = error,
			AppEvent::Registration(Ok(())) => {
				self.status = "註冊已送出；若專案要求信箱驗證，請先完成驗證再登入。".to_owned();
			}
			AppEvent::Registration(Err(error)) => self.status = error,
			AppEvent::Dashboard { rooms, invites } => {
				match rooms {
					Ok(rooms) => self.rooms = rooms,
					Err(error) => self.status = error,
				}
				match invites {
					Ok(invites) => self.pending_invites = invites,
					Err(error) => self.status = error,
				}
			}
			AppEvent::Messages { room_id, result } => {
				if self.selected_room_id == Some(room_id) {
					match result {
						Ok(messages) => self.messages = messages,
						Err(error) => self.status = error,
					}
				}
			}
			AppEvent::Search(Ok(profiles)) => self.profile_results = profiles,
			AppEvent::Search(Err(error)) => self.status = error,
			AppEvent::InvitationSent(username) => {
				self.status = format!("已邀請 {username}。等待對方接受。");
				self.profile_results.clear();
			}
			AppEvent::RoomCreated(Ok(room)) => {
				self.status = "聊天室已建立。".to_owned();
				self.rooms.insert(0, room.clone());
				self.load_messages(room.id);
			}
			AppEvent::RoomCreated(Err(error)) | AppEvent::MessageSent(Err(error)) => {
				self.status = error;
			}
			AppEvent::MessageSent(Ok(message)) => {
				if self.selected_room_id == Some(message.room_id) {
					self.messages.push(message);
				}
			}
			AppEvent::InvitationAccepted {
				room_id,
				rooms,
				messages,
				invites,
			} => {
				self.selected_room_id = Some(room_id);
				match rooms {
					Ok(rooms) => self.rooms = rooms,
					Err(error) => self.status = error,
				}
				match messages {
					Ok(messages) => self.messages = messages,
					Err(error) => self.status = error,
				}
				match invites {
					Ok(invites) => self.pending_invites = invites,
					Err(error) => self.status = error,
				}
				self.status = "邀請已接受，私聊已建立。".to_owned();
			}
		}
	}

	fn show_login(&mut self, ui: &mut egui::Ui) {
		ui.vertical_centered(|ui| {
			ui.add_space(64.0);
			ui.heading(RichText::new("InfoTransfer").size(30.0));
			ui.label(RichText::new("CHAT / PEOPLE").small().color(Color32::GRAY));
			ui.add_space(28.0);
			ui.add_sized(
				[340.0, 30.0],
				TextEdit::singleline(&mut self.supabase_url).hint_text("Supabase project URL"),
			);
			ui.add_sized(
				[340.0, 30.0],
				TextEdit::singleline(&mut self.anon_key)
					.password(true)
					.hint_text("Supabase anon key"),
			);
			ui.add_space(10.0);
			ui.add_sized(
				[340.0, 30.0],
				TextEdit::singleline(&mut self.email).hint_text("Email"),
			);
			ui.add_sized(
				[340.0, 30.0],
				TextEdit::singleline(&mut self.password)
					.password(true)
					.hint_text("Password"),
			);
			ui.add_space(12.0);
			ui.horizontal(|ui| {
				if ui
					.add_enabled(!self.busy, egui::Button::new("登入"))
					.clicked()
				{
					self.start_login();
				}
				if ui
					.add_enabled(!self.busy, egui::Button::new("建立帳號"))
					.clicked()
				{
					self.start_registration();
				}
				if self.busy {
					ui.spinner();
				}
			});
			if !self.status.is_empty() {
				ui.add_space(10.0);
				ui.label(&self.status);
			}
		});
	}

	fn show_invites(&mut self, ui: &mut egui::Ui) {
		ui.horizontal(|ui| {
			ui.heading("好友邀請");
			if !self.pending_invites.is_empty() {
				ui.label(
					RichText::new(self.pending_invites.len().to_string())
						.strong()
						.color(Color32::from_rgb(184, 71, 46)),
				);
			}
		});

		if self.pending_invites.is_empty() {
			ui.label(RichText::new("目前沒有待處理邀請").color(Color32::GRAY));
		} else {
			for invite in &self.pending_invites {
				ui.horizontal(|ui| {
					ui.label(format!("{} 邀請你聊天", invite.username));
					let inviter_id = invite.inviter_id;
					if ui
						.add_enabled(!self.busy, egui::Button::new("接受"))
						.clicked()
					{
						self.accept_invite(inviter_id);
					}
				});
			}
		}
	}

	fn accept_invite(&mut self, _inviter_id: Uuid) {
		let Some(api) = self.api.clone() else {
			return;
		};
		self.launch(async move {
			let result = api.accept_my_friend_invite().await;
			match result {
				Ok(room_id) => {
					let (rooms, messages, invites) = tokio::join!(
						api.list_rooms(),
						api.list_messages(room_id, 100),
						api.list_pending_friend_invites()
					);
					AppEvent::InvitationAccepted {
						room_id,
						rooms: rooms.map_err(|error| error.to_string()),
						messages: messages.map_err(|error| error.to_string()),
						invites: invites.map_err(|error| error.to_string()),
					}
				}
				Err(error) => AppEvent::RoomCreated(Err(error.to_string())),
			}
		});
	}

	fn show_sidebar(&mut self, ui: &mut egui::Ui) {
		egui::Panel::left("chat_sidebar")
			.resizable(true)
			.default_size(270.0)
			.show(ui, |ui| {
				ui.heading("好友邀請");
				if self.pending_invites.is_empty() {
					ui.label(RichText::new("沒有新邀請").color(Color32::GRAY));
				}
				let invites = self.pending_invites.clone();
				for invite in invites {
					ui.horizontal(|ui| {
						ui.label(format!("{} 邀請你", invite.username));
						if ui
							.add_enabled(!self.busy, egui::Button::new("接受"))
							.clicked()
						{
							self.accept_invite(invite.inviter_id);
						}
					});
				}

				ui.separator();
				ui.heading("尋找好友");
				ui.horizontal(|ui| {
					ui.add(
						TextEdit::singleline(&mut self.profile_query)
							.hint_text("使用者名稱"),
					);
					if ui
						.add_enabled(!self.busy, egui::Button::new("搜尋"))
						.clicked()
					{
						self.search_profiles();
					}
				});
				let profiles = self.profile_results.clone();
				for profile in profiles {
					let is_self = Some(profile.id) == self.user_id;
					ui.horizontal(|ui| {
						ui.label(&profile.username);
						if !is_self
							&& ui
								.add_enabled(!self.busy, egui::Button::new("邀請"))
								.clicked()
						{
							self.invite_profile(profile);
						}
					});
				}

				ui.separator();
				ui.horizontal(|ui| {
					ui.heading("聊天室");
					if ui
						.add_enabled(!self.busy, egui::Button::new("重新整理"))
						.clicked()
					{
						self.refresh_dashboard();
					}
				});
				ui.horizontal(|ui| {
					ui.add(
						TextEdit::singleline(&mut self.room_name)
							.hint_text("新聊天室名稱"),
					);
					if ui
						.add_enabled(!self.busy, egui::Button::new("建立"))
						.clicked()
					{
						self.create_room();
					}
				});

				ScrollArea::vertical().show(ui, |ui| {
					let rooms = self.rooms.clone();
					for room in rooms {
						let label = room.name.as_deref().unwrap_or("未命名聊天室");
						let selected = self.selected_room_id == Some(room.id);
						if ui
							.selectable_label(selected, format!("{}  ·  {}", label, room.id))
							.clicked()
						{
							self.load_messages(room.id);
						}
					}
				});

				if !self.status.is_empty() {
					ui.separator();
					ui.label(&self.status);
				}
				if self.busy {
					ui.spinner();
				}
			});
	}

	fn search_profiles(&mut self) {
		let Some(api) = self.api.clone() else {
			return;
		};
		let query = self.profile_query.trim().to_owned();
		if query.is_empty() {
			self.status = "請輸入使用者名稱。".to_owned();
			return;
		}
		self.launch(async move {
			AppEvent::Search(
				api.search_profiles(&query)
					.await
					.map_err(|error| error.to_string()),
			)
		});
	}

	fn invite_profile(&mut self, profile: ProfileSummary) {
		let Some(api) = self.api.clone() else {
			return;
		};
		self.launch(async move {
			let result = api.send_friend_invite(profile.id).await;
			match result {
				Ok(()) => AppEvent::InvitationSent(profile.username),
				Err(error) => AppEvent::RoomCreated(Err(error.to_string())),
			}
		});
	}

	fn create_room(&mut self) {
		let (Some(api), Some(user_id)) = (self.api.clone(), self.user_id) else {
			return;
		};
		let room_name = self.room_name.trim().to_owned();
		let room_name = (!room_name.is_empty()).then_some(room_name);
		self.launch(async move {
			AppEvent::RoomCreated(
				api.create_room(user_id, room_name.as_deref())
					.await
					.map_err(|error| error.to_string()),
			)
		});
	}

	fn send_message(&mut self) {
		let (Some(api), Some(user_id), Some(room_id)) =
			(self.api.clone(), self.user_id, self.selected_room_id)
		else {
			return;
		};
		let content = self.message_draft.trim().to_owned();
		if content.is_empty() {
			return;
		}
		self.launch(async move {
			AppEvent::MessageSent(
				api.send_message(room_id, user_id, &content)
					.await
					.map_err(|error| error.to_string()),
			)
		});
	}

	fn show_conversation(&mut self, ui: &mut egui::Ui) {
		let Some(room_id) = self.selected_room_id else {
			ui.vertical_centered(|ui| {
				ui.add_space(80.0);
				ui.heading("選擇一個聊天室");
				ui.label("好友邀請接受後，私聊會自動建立並顯示在左側。");
			});
			return;
		};

		let room_name = self
			.rooms
			.iter()
			.find(|room| room.id == room_id)
			.and_then(|room| room.name.as_deref())
			.unwrap_or("聊天室")
			.to_owned();
		ui.horizontal(|ui| {
			ui.heading(room_name);
			ui.label(RichText::new(room_id.to_string()).small().color(Color32::GRAY));
		});
		ui.separator();

		ScrollArea::vertical()
			.auto_shrink([false, false])
			.stick_to_bottom(true)
			.show(ui, |ui| {
				for message in &self.messages {
					let own_message = Some(message.sender_id) == self.user_id;
					let color = if own_message {
						Color32::from_rgb(24, 105, 91)
					} else {
						Color32::from_rgb(43, 76, 105)
					};
					ui.horizontal(|ui| {
						ui.label(RichText::new(message.sender_id.to_string()).small().color(color));
						ui.label(&message.content);
						ui.label(
							RichText::new(&message.created_at)
								.small()
								.color(Color32::GRAY),
						);
					});
					ui.add_space(5.0);
				}
			});

		ui.separator();
		ui.horizontal(|ui| {
			let response = ui.add_sized(
				[ui.available_width() - 70.0, 32.0],
				TextEdit::singleline(&mut self.message_draft).hint_text("輸入訊息"),
			);
			let enter_pressed = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
			if ui
				.add_enabled(!self.busy, egui::Button::new("傳送"))
				.clicked()
				|| enter_pressed
			{
				self.send_message();
			}
		});
	}
}

impl eframe::App for ChatApp {
	fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
		self.handle_events();

		if self.api.is_some()
			&& !self.busy
			&& self.last_refresh.elapsed() >= Duration::from_secs(20)
		{
			self.refresh_dashboard();
		}

		let ctx = ui.ctx().clone();
		ctx.request_repaint_after(Duration::from_secs(1));

		if self.api.is_none() {
			egui::CentralPanel::default().show(ui, |ui| self.show_login(ui));
			return;
		}

		egui::Panel::top("app_header").show(ui, |ui| {
			ui.horizontal(|ui| {
				ui.label(RichText::new("INFO / TRANSFER").strong());
				ui.separator();
				ui.label("即時聊天");
				ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
					if ui.button("登出").clicked() {
						self.api = None;
						self.user_id = None;
						self.rooms.clear();
						self.messages.clear();
						self.pending_invites.clear();
						self.selected_room_id = None;
						self.status.clear();
					}
				});
			});
		});

		self.show_sidebar(ui);
		egui::CentralPanel::default().show(ui, |ui| self.show_conversation(ui));
	}
}
