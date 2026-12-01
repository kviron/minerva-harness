use super::urls::{page_url, percent_path};
use openidea_plugin::{Error, HttpRequest, HttpResponse, host};
use scraper::{Html, Selector};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use url::Url;

fn invalid(message: &str) -> Error {
    Error::Invalid(message.into())
}
fn selector(value: &str) -> Selector {
    Selector::parse(value).unwrap()
}

pub(super) struct Session {
    cookies: BTreeMap<String, String>,
    origin: Url,
    last_url: Option<Url>,
}
impl Session {
    pub(super) fn send(&mut self, mut url: Url, mut form: Option<String>) -> Result<HttpResponse, Error> {
        for _ in 0..5 {
            if url.origin() != self.origin.origin() || !url.username().is_empty() || url.password().is_some() {
                return Err(invalid("Переадресация за пределы сайта запрещена."));
            }
            let mut request = match &form {
                Some(body) => HttpRequest::post(url.as_str(), body.as_bytes().to_vec())
                    .header("Content-Type", "application/x-www-form-urlencoded"),
                None => HttpRequest::get(url.as_str()),
            }
            .header("X-OpenIDEA-Redirect", "manual");
            if form.is_some() && url.path() == "/doku.php" {
                request.headers.push(("X-OpenIDEA-Form-Secrets".into(), "1".into()));
            }
            request.timeout_ms = Some(25_000);
            request.headers.push((
                "Cookie".into(),
                self.cookies.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; "),
            ));
            let response = host::fetch(&request).map_err(|_| {
                Error::Failed("Не удалось прочитать сайт OE. Проверьте сеть и разрешения плагина.".into())
            })?;
            for (name, value) in &response.headers {
                if name.eq_ignore_ascii_case("set-cookie")
                    && let Some((key, value)) = value.split(';').next().unwrap_or("").split_once('=')
                {
                    self.cookies.insert(key.into(), value.into());
                }
            }
            if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
                let location = response
                    .headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("location"))
                    .ok_or_else(|| invalid("Нет адреса переадресации."))?;
                url = url.join(&location.1).map_err(|_| invalid("Некорректная переадресация."))?;
                // Never replay a form POST on a redirect, including 307/308.
                form = None;
                continue;
            }
            if !(200..300).contains(&response.status) {
                return Err(Error::Failed(format!("Сайт OE: HTTP {}", response.status)));
            }
            if response.body.len() > 2 * 1024 * 1024 {
                return Err(invalid("Страница превышает 2 MiB."));
            }
            self.last_url = Some(url);
            return Ok(response);
        }
        Err(invalid("Слишком много переадресаций сайта."))
    }
}
fn decode(response: &HttpResponse) -> String {
    let content_type = response
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");
    let charset = content_type
        .split(';')
        .find_map(|part| part.trim().strip_prefix("charset="))
        .unwrap_or("utf-8")
        .trim_matches('"');
    encoding_rs::Encoding::for_label(charset.as_bytes())
        .unwrap_or(encoding_rs::UTF_8)
        .decode(&response.body)
        .0
        .into_owned()
}
pub(super) fn login(address: &str) -> Result<Session, Error> {
    let url = page_url(address)?;
    let login =
        crate::user::oedn_login().ok_or_else(|| invalid("Сохраните логин пользователя OE в настройках плагина."))?;
    if !crate::user::password_is_set() {
        return Err(invalid("Сохраните пароль пользователя OE в настройках плагина."));
    }
    let mut session = Session { cookies: BTreeMap::new(), origin: url.clone(), last_url: None };
    let login_url = url.join("/doku.php").unwrap();
    let initial = decode(&session.send(login_url.clone(), None)?);
    let document = Html::parse_document(&initial);
    let token =
        document.select(&selector("input[name=sectok]")).next().and_then(|e| e.value().attr("value")).unwrap_or("");
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([("do", "login"), ("u", login.as_str()), ("p", "{{secret:oe-user-password}}"), ("sectok", token)])
        .finish();
    session.send(login_url, Some(body))?;
    Ok(session)
}
/// Owns an ephemeral authenticated session; never persists cookies or credentials.
#[derive(Default)]
pub(super) struct Client {
    session: Option<(std::time::Instant, Session)>,
}
impl Client {
    pub fn read(&mut self, address: &str) -> Result<Value, Error> {
        let url = page_url(address)?;
        if url.host_str() != Some("dev.oe-it.ru") {
            return request(address, None);
        }
        let reuse = self.session.as_ref().is_some_and(|(loaded, s)| {
            loaded.elapsed() < std::time::Duration::from_secs(60) && s.origin.origin() == url.origin()
        });
        if !reuse {
            self.session = Some((std::time::Instant::now(), login(address)?));
        }
        let result = request_in(&mut self.session.as_mut().unwrap().1, url, None);
        if result.is_err() {
            self.session = None;
        }
        result
    }
}
pub fn read(address: &str) -> Result<Value, Error> {
    request(address, None)
}
pub(super) fn request(address: &str, form: Option<String>) -> Result<Value, Error> {
    let url = page_url(address)?;
    let mut session = if url.host_str() == Some("oe-it.ru") && form.is_none() {
        Session { cookies: BTreeMap::new(), origin: url.clone(), last_url: None }
    } else {
        login(address)?
    };
    request_in(&mut session, url, form)
}
fn request_in(session: &mut Session, url: Url, form: Option<String>) -> Result<Value, Error> {
    let response = session.send(url.clone(), form)?;
    let final_url = session.last_url.as_ref().unwrap_or(&url);
    let content = decode(&response);
    if content.contains("id=\"dw__login\"")
        || content.contains("\"ACT\":\"denied\"")
        || content.contains("\"ACT\":\"login\"")
    {
        return Err(invalid("Вход не выполнен или нет доступа к странице."));
    }
    let content_type = response
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("text/html");
    super::parse::page(final_url, content_type, content)
}

pub(super) fn rdp_file(address: &str) -> Result<Value, Error> {
    use base64::Engine;
    let url = page_url(address)?;
    let path = percent_path(&url);
    if url.host_str() != Some("dev.oe-it.ru")
        || url.query().is_some()
        || !path.starts_with("/клиенты:rdp/")
        || !path.ends_with(".oe-rdp2")
        || path.trim_start_matches("/клиенты:rdp/").contains('/')
    {
        return Err(invalid("Недопустимая ссылка RDP."));
    }
    let mut session = login(address)?;
    let response = session.send(url, None)?;
    if response.headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v.contains("text/html")) {
        return Err(invalid("Вместо RDP получена HTML-страница."));
    }
    Ok(
        json!({"url":address,"encoding":"base64","content":base64::engine::general_purpose::STANDARD.encode(&response.body)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_actions_and_external_hosts() {
        for address in [
            "https://evil.test/a",
            "https://dev.oe-it.ru/a?do=delete",
            "https://dev.oe-it.ru/a?do=edit",
            "https://user@dev.oe-it.ru/a",
            "http://dev.oe-it.ru/a",
        ] {
            assert!(page_url(address).is_err(), "{address}");
        }
        assert!(page_url("https://dev.oe-it.ru/разработка:scripts:hf.php?hfid=42").is_ok());
        assert!(page_url("https://dev.oe-it.ru/doku.php?do=search&q=test").is_ok());
    }
    #[test]
    fn logs_in_with_saved_identity_and_keeps_cookies() {
        use openidea_plugin::mock::MockHost;
        let mock = MockHost::install().with_capabilities(&["secrets", "net:dev.oe-it.ru"]);
        mock.set_setting("oeUserLogin", r#""user""#);
        mock.set_secret("oe-user-password", "hidden");
        mock.on_fetch(|request| {
            assert!(request.headers.iter().any(|(k, v)| k == "X-OpenIDEA-Redirect" && v == "manual"));
            let text = if request.method == "POST" {
                let pairs: BTreeMap<_, _> =
                    url::form_urlencoded::parse(request.body.as_ref().unwrap()).into_owned().collect();
                assert_eq!(pairs["u"], "user");
                assert_eq!(pairs["p"], "{{secret:oe-user-password}}");
                assert_eq!(pairs["sectok"], "token");
                assert!(request.headers.iter().any(|(k, v)| k == "Cookie" && v == "session=abc"));
                "ok"
            } else if request.url.ends_with("/doku.php") {
                "<input name='sectok' value='token'>"
            } else {
                "<main><textarea name='body[r-3.7]'>select 1</textarea></main>"
            };
            Ok(HttpResponse {
                status: 200,
                headers: vec![("Set-Cookie".into(), "session=abc; HttpOnly".into())],
                body: text.as_bytes().to_vec(),
            })
        });
        let page = read("https://dev.oe-it.ru/start").unwrap();
        assert_eq!(page["fields"][0]["value"], "select 1");
    }
}
