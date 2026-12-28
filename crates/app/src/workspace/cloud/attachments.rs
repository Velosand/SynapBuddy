//! Content-addressed attachments are inert Markdown links. The HTTP client
//! always targets the configured service, never a URL supplied by the note.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const MAX_BYTES: usize = 16 * 1024 * 1024;
const SCHEME: &str = "synap-asset:";

fn valid_digest(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn name_hint(name: &str) -> String {
    // File names cross trust boundaries. Exclude separators, markup, bidi
    // controls, alternate data streams and Windows device names.
    let mut name: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    name.truncate(name.floor_char_boundary(180));
    let name = name.trim_matches([' ', '.']);
    let stem = name.split('.').next().unwrap_or("").trim().to_uppercase();
    if stem.is_empty()
        || matches!(stem.as_str(), "CON" | "NUL" | "PRN" | "AUX")
        || ["LPT", "COM"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|s| s.chars().count() == 1 && s.chars().all(char::is_numeric))
        })
    {
        return "attachment.bin".into();
    }
    name.into()
}

pub(crate) fn references(markdown: &str) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    markdown::live_spans(markdown)
        .into_iter()
        .filter_map(|span| {
            let digest = span.style.link.as_ref()?.strip_prefix(SCHEME)?;
            if !valid_digest(digest) || !seen.insert(digest.to_owned()) {
                return None;
            }
            Some((digest.into(), name_hint(markdown.get(span.range)?)))
        })
        .collect()
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

async fn transfer(mut request: ehttp::Request, token: &str) -> Result<Vec<u8>> {
    request
        .headers
        .insert("Authorization", format!("Bearer {token}"));
    let response = ehttp::fetch_async(request)
        .await
        .ok()
        .context("Transfer failed")?;
    ensure!(
        response.ok && (1..=MAX_BYTES).contains(&response.bytes.len()),
        "Invalid transfer"
    );
    Ok(response.bytes)
}

async fn upload(id: Uuid, token: &str, name: String, data: Vec<u8>) -> Result<String> {
    ensure!(
        (1..=MAX_BYTES).contains(&data.len()),
        "Unsupported file size"
    );
    let hash = digest(&data);
    let mut request =
        ehttp::Request::post(format!("{}/v1/workspaces/{id}/assets", endpoint()), data);
    request.headers = ehttp::Headers::new(&[("Content-Type", "application/octet-stream")]);
    let response: Value = serde_json::from_slice(&transfer(request, token).await?)?;
    ensure!(response["digest"] == hash, "Attachment digest mismatch");
    Ok(format!("[{}]({SCHEME}{hash})\n", name_hint(&name)))
}

impl Session {
    pub(crate) fn upload_attachment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(token)) = (self.cloud.workspace, self.cloud.token.clone()) else {
            return;
        };
        let note = self.book.current().id();
        let choice = platform::choose(cx);
        self.cloud.notice = Some("cloud-uploading");
        cx.notify();
        cx.spawn_in(window, async move |weak, cx| {
            let outcome = async {
                let Some((name, bytes)) = choice.await? else {
                    return Ok(None);
                };
                let active = weak.update_in(cx, |this, _, _| {
                    this.cloud.workspace == Some(id)
                        && this.cloud.token.as_ref() == Some(&token)
                        && this.book.current().id() == note
                })?;
                ensure!(active, "Changed note");
                upload(id, &token, name, bytes).await.map(Some)
            }
            .await;
            let _ = weak.update_in(cx, |this, window, cx| {
                if this.cloud.workspace != Some(id) || this.cloud.token.as_ref() != Some(&token) {
                    return;
                }
                this.cloud.notice = match outcome {
                    Ok(Some(link)) if this.book.current().id() == note => {
                        this.editor.update(cx, |editor, cx| {
                            let end = editor.text().len();
                            let gap = if end == 0 {
                                ""
                            } else if editor.text().ends_with('\n') {
                                "\n"
                            } else {
                                "\n\n"
                            };
                            editor.replace_range(end..end, &format!("{gap}{link}"), window, cx);
                        });
                        Some("cloud-attachment-saved")
                    }
                    Ok(None) => None,
                    _ => Some("cloud-attachment-failed"),
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn download_attachment(
        &mut self,
        hash: &str,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(id), Some(token)) = (self.cloud.workspace, self.cloud.token.clone()) else {
            return;
        };
        if !valid_digest(hash) {
            return;
        }
        let hash = hash.to_owned();
        let name = name_hint(name);
        let request =
            ehttp::Request::get(format!("{}/v1/workspaces/{id}/assets/{hash}", endpoint()));
        self.cloud.notice = Some("cloud-downloading");
        cx.notify();
        cx.spawn_in(window, async move |weak, cx| {
            let outcome: Result<bool> = async {
                let data = transfer(request, &token).await?;
                ensure!(digest(&data) == hash, "Attachment digest mismatch");
                let save = weak.update_in(cx, |this, _, cx| {
                    (this.cloud.workspace == Some(id) && this.cloud.token.as_ref() == Some(&token))
                        .then(|| platform::save(cx, name, data))
                })?;
                save.context("Workspace changed")?.await
            }
            .await;
            let _ = weak.update_in(cx, |this, _, cx| {
                if this.cloud.workspace == Some(id) && this.cloud.token.as_ref() == Some(&token) {
                    this.cloud.notice = match outcome {
                        Ok(true) => Some("cloud-attachment-saved"),
                        Ok(false) => None,
                        Err(_) => Some("cloud-attachment-failed"),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

type Choice = Result<Option<(String, Vec<u8>)>>;

#[cfg(not(target_family = "wasm"))]
mod platform {
    use super::*;
    use std::{
        fs::File,
        io::{Read, Write},
    };
    pub(super) fn choose(cx: &App) -> impl Future<Output = Choice> + use<> {
        let choice = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let executor = cx.background_executor().clone();
        async move {
            let Some(path) = choice.await??.and_then(|mut paths| paths.pop()) else {
                return Ok(None);
            };
            executor
                .spawn(async move {
                    let name = path
                        .file_name()
                        .context("Invalid file name")?
                        .to_string_lossy()
                        .to_string();
                    let file = File::open(path)?;
                    let metadata = file.metadata()?;
                    ensure!(
                        metadata.is_file() && metadata.len() <= MAX_BYTES as u64,
                        "Unsupported file"
                    );
                    let mut bytes = Vec::new();
                    file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
                    Ok(Some((name, bytes)))
                })
                .await
        }
    }

    pub(super) fn save(
        cx: &App,
        name: String,
        data: Vec<u8>,
    ) -> impl Future<Output = Result<bool>> + use<> {
        let dir = directories::UserDirs::new()
            .map(|dirs| dirs.download_dir().unwrap_or(dirs.home_dir()).to_owned())
            .unwrap_or_else(std::env::temp_dir);
        let destination = cx.prompt_for_new_path(&dir, Some(&name));
        let executor = cx.background_executor().clone();
        async move {
            let Some(path) = destination.await?? else {
                return Ok(false);
            };
            executor
                .spawn(async move {
                    let mut file = tempfile::NamedTempFile::new_in(
                        path.parent().context("No output directory")?,
                    )?;
                    file.write_all(&data)?;
                    file.as_file().sync_all()?;
                    file.persist_noclobber(path)?;
                    Ok(true)
                })
                .await
        }
    }
}

#[cfg(target_family = "wasm")]
mod platform {
    use super::*;
    use js_sys::{Array, Promise, Uint8Array};
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{Blob, Event, File, HtmlAnchorElement, HtmlInputElement, Url};

    fn element<T: JsCast>(tag: &str) -> Result<T> {
        web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.create_element(tag).ok())
            .and_then(|e| e.dyn_into().ok())
            .context("Browser element unavailable")
    }

    pub(super) fn choose(_cx: &App) -> impl Future<Output = Choice> + use<> {
        // Open the file chooser synchronously during the user's click gesture.
        let promise = Promise::new(&mut |resolve, reject| {
            let Ok(input) = element::<HtmlInputElement>("input") else {
                let _ = reject.call0(&JsValue::NULL);
                return;
            };
            input.set_type("file");
            let done = Closure::once_into_js(move |event: Event| {
                let file = event
                    .target()
                    .and_then(|v| v.dyn_into::<HtmlInputElement>().ok())
                    .and_then(|el| el.files())
                    .and_then(|files| files.get(0));
                let _ = resolve.call1(&JsValue::NULL, &JsValue::from(file));
            });
            input.set_onchange(Some(done.unchecked_ref()));
            if input
                .add_event_listener_with_callback("cancel", done.unchecked_ref())
                .is_err()
            {
                let _ = reject.call0(&JsValue::NULL);
                return;
            }
            input.click();
        });
        async move {
            let value = JsFuture::from(promise)
                .await
                .ok()
                .context("No file picker")?;
            let Ok(file) = value.dyn_into::<File>() else {
                return Ok(None);
            };
            ensure!(file.size() <= MAX_BYTES as f64, "File too large");
            let buffer = JsFuture::from(file.array_buffer())
                .await
                .ok()
                .context("File unavailable")?;
            Ok(Some((file.name(), Uint8Array::new(&buffer).to_vec())))
        }
    }

    pub(super) fn save(
        _cx: &App,
        name: String,
        data: Vec<u8>,
    ) -> impl Future<Output = Result<bool>> + use<> {
        async move {
            let anchor = element::<HtmlAnchorElement>("a")?;
            let chunks = Array::of1(&Uint8Array::from(data.as_slice()));
            let blob = Blob::new_with_u8_array_sequence(&chunks)
                .ok()
                .context("Blob unavailable")?;
            let url = Url::create_object_url_with_blob(&blob)
                .ok()
                .context("Download unavailable")?;
            anchor.set_download(&name);
            anchor.set_href(&url);
            anchor.click();
            let cleanup = Closure::once_into_js(move || {
                let _ = Url::revoke_object_url(&url);
            });
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                    cleanup.unchecked_ref(),
                    1000,
                );
            }
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_valid_inert_attachment_links_are_listed_once() {
        let id = digest(b"body");
        let text = format!(
            "[file.txt]({SCHEME}{id})\n[same]({SCHEME}{id})\n[bad]({SCHEME}../secret)\n\n    [code]({SCHEME}{})",
            digest(b"code")
        );
        assert_eq!(references(&text), vec![(id, "file.txt".into())]);
        assert!(!valid_digest(&"F".repeat(64)));
        assert_eq!(name_hint("CON.txt"), "attachment.bin");
        assert_eq!(name_hint("a/b:c[d]"), "a-b-c-d-");
    }
}
