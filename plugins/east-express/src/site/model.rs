//! Typed inputs and invariants shared by website use cases.
use openidea_plugin::Error;
use serde::{Deserialize, Serialize};
fn bad(s: &str) -> Error {
    Error::Invalid(s.into())
}
fn re(pattern: &str, value: &str) -> bool {
    regex::Regex::new(pattern).unwrap().is_match(value)
}
fn bounded(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "lowercase")]
pub(super) enum Scope {
    Selected { clients: Vec<String> },
    Release { releases: Vec<String> },
    All,
    Test,
}
impl Scope {
    pub(super) fn kind(&self) -> &str {
        match self {
            Self::Selected { .. } => "selected",
            Self::Release { .. } => "release",
            Self::All => "all",
            Self::Test => "test",
        }
    }
    pub(super) fn clients(&self) -> String {
        if let Self::Selected { clients } = self { clients.join(",") } else { String::new() }
    }
    pub(super) fn validate(&self) -> Result<(), Error> {
        match self {
            Self::Selected { clients }
                if clients.is_empty()
                    || clients.len() > 500
                    || clients.iter().any(|c| !re(r"^[a-zA-Z0-9_-]{1,80}$", c))
                    || clients.iter().collect::<std::collections::BTreeSet<_>>().len() != clients.len() =>
            {
                Err(bad("Некорректный список клиентов."))
            }
            Self::Release { releases }
                if releases.is_empty() || releases.len() > 20 || releases.iter().any(|r| !re(r"^r-\d+\.\d+$", r)) =>
            {
                Err(bad("Некорректный список релизов."))
            }
            _ => Ok(()),
        }
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Release {
    pub(super) release: String,
    pub(super) wave_from: String,
    #[serde(default)]
    pub(super) revision: Option<u64>,
    pub(super) body: String,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Payload {
    #[serde(rename = "type")]
    pub(super) kind: String,
    pub(super) worknumber: String,
    pub(super) scope: Scope,
    pub(super) branch: String,
    pub(super) comment: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) pfspu_id: Option<u64>,
    pub(super) releases: Vec<Release>,
}
impl Payload {
    pub(super) fn validate(&self) -> Result<(), Error> {
        self.scope.validate()?;
        if !matches!(self.kind.as_str(), "hf" | "pf" | "pf-spu" | "patch" | "test")
            || !re(r"^\d+(?:[ ,]+\d+)*$", &self.worknumber)
            || self.worknumber.len() > 500
            || !matches!(self.branch.as_str(), "" | "ric" | "edu")
            || !bounded(&self.comment, 10000)
            || matches!(self.scope, Scope::Release { .. })
            || self.releases.is_empty()
            || self.releases.len() > 20
        {
            return Err(bad("Некорректные параметры ХФ."));
        }
        if self.releases.iter().map(|r| &r.release).collect::<std::collections::BTreeSet<_>>().len()
            != self.releases.len()
        {
            return Err(bad("Повторяющийся релиз."));
        }
        for r in &self.releases {
            if !re(r"^r-\d+\.\d+$", &r.release) || !bounded(&r.wave_from, 80) || r.body.len() > 500000 {
                return Err(bad("Некорректный релиз ХФ."));
            }
            if self.kind == "pf-spu" {
                if self.pfspu_id.unwrap_or(0) == 0 || !r.body.is_empty() {
                    return Err(bad("Отмена СПУ требует ID и пустые скрипты."));
                }
            } else if self.pfspu_id.is_some() || !bounded(&r.body, 500000) {
                return Err(bad("Требуется скрипт ХФ."));
            }
            if matches!(self.kind.as_str(), "patch" | "test") != r.revision.is_none() || r.revision == Some(0) {
                return Err(bad("Некорректная верхняя ревизия."));
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Operation {
    pub(super) operation_id: uuid::Uuid,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Query {
    pub(super) operation_id: uuid::Uuid,
    pub(super) sql: String,
    pub(super) scope: Scope,
    #[serde(default)]
    pub(super) excluded_clients: Vec<String>,
    pub(super) revision_from: Option<u64>,
    pub(super) comment: String,
}

impl Query {
    pub(super) fn validate(&self) -> Result<(), Error> {
        super::sql::validate_select(&self.sql)?;
        self.scope.validate()?;
        if matches!(self.scope, Scope::Test)
            || !bounded(&self.sql, 100000)
            || !bounded(&self.comment, 2000)
            || self.excluded_clients.len() > 500
            || self.excluded_clients.iter().any(|c| !re(r"^[a-zA-Z0-9_-]{1,80}$", c))
        {
            return Err(bad("Некорректные параметры запроса."));
        }
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HotfixOptions {
    pub types: Vec<String>,
    pub scopes: Vec<String>,
    pub branches: Vec<String>,
    pub releases: Vec<ReleaseOptions>,
}
#[derive(Serialize)]
pub(super) struct ReleaseOptions {
    pub release: String,
    pub waves: Vec<WaveOption>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct WaveOption {
    pub value: String,
    pub label: String,
    pub revision_from: Option<u64>,
}
impl Payload {
    pub(super) fn validate_options(&self, o: &HotfixOptions) -> Result<(), Error> {
        if !o.types.contains(&self.kind)
            || !o.scopes.iter().any(|s| s == self.scope.kind())
            || !o.branches.contains(&self.branch)
        {
            return Err(bad("Тип, область или ветка отсутствует в форме OEDN."));
        }
        for r in &self.releases {
            let wave = o
                .releases
                .iter()
                .find(|x| x.release == r.release)
                .and_then(|x| x.waves.iter().find(|w| w.value == r.wave_from))
                .ok_or_else(|| bad("Релиз или волна отсутствует в форме OEDN."))?;
            if r.revision.zip(wave.revision_from).is_some_and(|(upper, lower)| upper < lower) {
                return Err(bad("Верхняя ревизия предшествует выбранной волне."));
            }
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub(super) struct QueryOptions {
    pub scopes: Vec<String>,
    pub releases: Vec<String>,
}
impl Query {
    pub(super) fn validate_options(&self, o: &QueryOptions) -> Result<(), Error> {
        if !o.scopes.iter().any(|s| s == self.scope.kind()) {
            return Err(bad("Область отсутствует в форме OEDN."));
        }
        if let Scope::Release { releases } = &self.scope
            && releases.iter().any(|r| !o.releases.contains(r))
        {
            return Err(bad("Релиз отсутствует в форме OEDN."));
        }
        Ok(())
    }
}
