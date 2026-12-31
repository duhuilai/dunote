use reqwest::{Client, Method, Url};
use std::path::Path;
use std::time::Duration;
use tauri::Manager;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AiHttpRequest {
  url: String,
  method: String,
  headers: Vec<(String, String)>,
  body: Option<String>,
  timeout_ms: u64,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AiTranscriptionRequest {
  url: String,
  headers: Vec<(String, String)>,
  file_path: String,
  file_name: String,
  mime_type: String,
  model: String,
  language: String,
  response_format: String,
  timeout_ms: u64,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AiHttpResponse {
  status: u16,
  status_text: String,
  body: String,
}

fn validated_ai_url(raw: &str) -> Result<Url, String> {
  let url = Url::parse(raw).map_err(|_| "AI_HTTP: API 地址格式无效".to_string())?;
  let is_local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
  if url.scheme() != "https" && !(url.scheme() == "http" && is_local) {
    return Err("AI_HTTP: API 地址必须使用 HTTPS，仅本机地址可使用 HTTP".to_string());
  }
  if !url.username().is_empty() || url.password().is_some() {
    return Err("AI_HTTP: API 地址不能包含用户名或密码".to_string());
  }
  Ok(url)
}

fn ai_timeout(timeout_ms: u64) -> Duration {
  Duration::from_millis(timeout_ms.clamp(5_000, 180_000))
}

fn map_request_error(error: reqwest::Error) -> String {
  if error.is_timeout() {
    "AI_TIMEOUT: AI 服务响应超时".to_string()
  } else {
    format!("AI_NETWORK: {error}")
  }
}

fn ai_client(timeout_ms: u64) -> Result<Client, String> {
  Client::builder()
    .timeout(ai_timeout(timeout_ms))
    .redirect(reqwest::redirect::Policy::limited(10))
    .user_agent("duNote/0.2.38")
    .build()
    .map_err(map_request_error)
}

fn apply_headers(
  mut request: reqwest::RequestBuilder,
  headers: &[(String, String)],
) -> reqwest::RequestBuilder {
  for (name, value) in headers {
    request = request.header(name, value);
  }
  request
}

async fn read_ai_response(response: reqwest::Response) -> Result<AiHttpResponse, String> {
  let status = response.status();
  let status_text = status.canonical_reason().unwrap_or_default().to_string();
  let body = response.text().await.map_err(map_request_error)?;
  Ok(AiHttpResponse {
    status: status.as_u16(),
    status_text,
    body,
  })
}

#[tauri::command]
async fn ai_http_request(request: AiHttpRequest) -> Result<AiHttpResponse, String> {
  let url = validated_ai_url(&request.url)?;
  let method = Method::from_bytes(request.method.as_bytes())
    .map_err(|_| "AI_HTTP: 不支持的请求方法".to_string())?;
  let client = ai_client(request.timeout_ms)?;
  let builder = apply_headers(client.request(method, url), &request.headers);
  let builder = match request.body {
    Some(body) => builder.body(body),
    None => builder,
  };
  let response = builder.send().await.map_err(map_request_error)?;
  read_ai_response(response).await
}

#[tauri::command]
async fn ai_transcribe_request(
  app: tauri::AppHandle,
  request: AiTranscriptionRequest,
) -> Result<AiHttpResponse, String> {
  let cache_dir = std::fs::canonicalize(
    app.path()
      .app_cache_dir()
      .map_err(|_| "AI_HTTP: 无法定位应用缓存目录".to_string())?,
  )
  .map_err(|_| "AI_HTTP: 无法访问应用缓存目录".to_string())?;
  let file_path = std::fs::canonicalize(Path::new(&request.file_path))
    .map_err(|_| "AI_HTTP: 无法读取录音临时文件".to_string())?;
  let file_name = file_path
    .file_name()
    .and_then(|name| name.to_str())
    .unwrap_or_default();
  if file_path.parent() != Some(cache_dir.as_path()) || !file_name.starts_with("dunote-ai-") {
    return Err("AI_HTTP: 录音临时文件路径无效".to_string());
  }
  let bytes = std::fs::read(&file_path).map_err(|_| "AI_HTTP: 无法读取录音数据".to_string())?;
  if bytes.len() > 200 * 1024 * 1024 {
    return Err("AI_HTTP: 录音文件超过 200 MB 限制".to_string());
  }

  let safe_name: String = request
    .file_name
    .chars()
    .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_'))
    .collect();
  let safe_name = if safe_name.is_empty() {
    "meeting-audio".to_string()
  } else {
    safe_name
  };
  let mime_type = if request.mime_type.starts_with("audio/") {
    request.mime_type
  } else {
    "application/octet-stream".to_string()
  };
  let part = reqwest::multipart::Part::bytes(bytes)
    .file_name(safe_name)
    .mime_str(&mime_type)
    .map_err(|_| "AI_HTTP: 录音文件类型无效".to_string())?;
  let form = reqwest::multipart::Form::new()
    .part("file", part)
    .text("model", request.model)
    .text("language", request.language)
    .text("response_format", request.response_format);

  let url = validated_ai_url(&request.url)?;
  let client = ai_client(request.timeout_ms)?;
  let builder = apply_headers(client.post(url), &request.headers).multipart(form);
  let response = builder.send().await.map_err(map_request_error)?;
  read_ai_response(response).await
}

/// 返回当前正在运行的主程序（exe / 可执行二进制）的绝对路径。
///
/// 用途：Windows 静默更新时，安装程序只能覆盖安装目录里的文件，无法得知该目录；
/// 而新版安装后要自动拉起，必须知道可执行文件的位置。这里由 Rust 侧直接读取
/// `std::env::current_exe()`，比在前端猜测 `%LOCALAPPDATA%\<产品名>` 可靠
/// （用户可能自定义过 NSIS 的安装目录）。
#[tauri::command]
fn app_exe_path() -> String {
  std::env::current_exe()
    .map(|p| p.to_string_lossy().to_string())
    .unwrap_or_default()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
  tauri::Builder::default()
    // 必须在 fs / dialog 之前注册：启动时恢复上次授权过的目录 scope
    .plugin(tauri_plugin_persisted_scope::init())
    .plugin(tauri_plugin_dialog::init())
    .plugin(tauri_plugin_fs::init())
    .plugin(tauri_plugin_shell::init())
    .plugin(tauri_plugin_http::init())
    .plugin(tauri_plugin_process::init())
    .setup(|app| {
      if cfg!(debug_assertions) {
        app.handle().plugin(
          tauri_plugin_log::Builder::default()
            .level(log::LevelFilter::Info)
            .build(),
        )?;
      }
      Ok(())
    })
    .invoke_handler(tauri::generate_handler![
      app_exe_path,
      ai_http_request,
      ai_transcribe_request
    ])
    .run(tauri::generate_context!())
    .expect("error while running tauri application");
}
