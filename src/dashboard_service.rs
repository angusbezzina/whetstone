//! Typed dashboard adapter over the same command service used by the CLI.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Deserialize;

use crate::dashboard::{BackendResponse, DashboardBackend};
use crate::service::{
    ChangeDefinition, ChangeKind, ChangeRequest, CommandService, DashRequest, RuleFields,
    ServiceRequest, ServiceResponse,
};

/// Keeps the dashboard's project authority fixed at process startup.
///
/// Request bodies deliberately have no `project_dir` field. This prevents an
/// authenticated browser session from turning the dashboard into an arbitrary
/// filesystem reader or writer.
pub struct CommandDashboardBackend {
    project_dir: PathBuf,
    inspect_request_id: Option<String>,
    service: CommandService,
    /// Who the dashboard acts for: a person when a person opened it, an agent
    /// (the default) otherwise, so automation never acts as a person.
    actor: crate::domain::ActorKind,
    /// Sees every mutation response after the service has answered it, so
    /// the foreground process can narrate what the dashboard recorded.
    /// Inspections are never reported.
    observer: Option<MutationObserver>,
}

/// Called with each mutation response; must not block the request thread.
pub type MutationObserver = Arc<dyn Fn(&ServiceResponse) + Send + Sync>;

impl std::fmt::Debug for CommandDashboardBackend {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CommandDashboardBackend")
            .field("project_dir", &self.project_dir)
            .field("inspect_request_id", &self.inspect_request_id)
            .field("observer", &self.observer.is_some())
            .finish_non_exhaustive()
    }
}

impl CommandDashboardBackend {
    pub fn new(project_dir: PathBuf, inspect_request_id: Option<String>) -> Self {
        Self {
            project_dir,
            inspect_request_id,
            service: CommandService,
            actor: crate::domain::ActorKind::Agent,
            observer: None,
        }
    }

    /// Act for `actor`: only a dashboard a person opened (never one started
    /// for automation) acts for a person.
    pub fn acting_as(mut self, actor: crate::domain::ActorKind) -> Self {
        self.actor = actor;
        self
    }

    /// Report each mutation response to `observer`.
    pub fn observed(mut self, observer: MutationObserver) -> Self {
        self.observer = Some(observer);
        self
    }

    fn response(response: ServiceResponse) -> BackendResponse {
        match serde_json::to_value(response) {
            Ok(value) => BackendResponse::json(200, &value),
            Err(error) => {
                invalid_request(format!("service response serialization failed: {error}"))
            }
        }
    }
}

impl DashboardBackend for CommandDashboardBackend {
    fn inspect(&self, request_body: &[u8]) -> BackendResponse {
        let query = if request_body.is_empty() {
            DashboardInspectRequest::default()
        } else {
            match serde_json::from_slice(request_body) {
                Ok(query) => query,
                Err(error) => {
                    return invalid_request(format!("invalid dashboard inspection: {error}"));
                }
            }
        };
        Self::response(self.service.execute(ServiceRequest::Dash(DashRequest {
            project_dir: self.project_dir.clone(),
            request_id: self.inspect_request_id.clone(),
            search: query.search,
            as_of: query.as_of,
            page_size: query.page_size,
            trail: false,
        })))
    }

    fn trail(&self) -> BackendResponse {
        let mut request =
            DashRequest::basic(self.project_dir.clone(), self.inspect_request_id.clone());
        request.trail = true;
        request.page_size = 1;
        let response = self.service.execute(ServiceRequest::Dash(request));
        match response
            .data
            .get("trail")
            .and_then(serde_json::Value::as_str)
        {
            Some(trail) => BackendResponse {
                status: 200,
                content_type: "text/tab-separated-values; charset=utf-8",
                body: trail.as_bytes().to_vec(),
            },
            None => invalid_request(response.summary),
        }
    }

    fn mutate(&self, request_body: &[u8]) -> BackendResponse {
        let request = match serde_json::from_slice::<DashboardCommand>(request_body) {
            Ok(request) => request.into_service_request(self.project_dir.clone(), self.actor),
            Err(error) => return invalid_request(format!("invalid dashboard command: {error}")),
        };
        let response = self.service.execute(request);
        if let Some(observer) = &self.observer {
            observer(&response);
        }
        Self::response(response)
    }

    fn pack_plan(&self) -> BackendResponse {
        Self::response(crate::service::pack_plan(&self.project_dir))
    }

    fn pack_export(&self, request_body: &[u8]) -> (BackendResponse, Option<String>) {
        let body = match serde_json::from_slice::<PackExportBody>(request_body) {
            Ok(body) => body,
            Err(error) => {
                return (
                    invalid_request(format!("invalid pack selection: {error}")),
                    None,
                )
            }
        };
        match crate::service::pack_text(&self.project_dir, &body.into_choice()) {
            Ok((text, name)) => (
                BackendResponse {
                    status: 200,
                    content_type: "application/json; charset=utf-8",
                    body: text.into_bytes(),
                },
                Some(name),
            ),
            Err(response) => (invalid_request(response.summary), None),
        }
    }

    fn pack_import(&self, request_body: &[u8]) -> BackendResponse {
        let body = match serde_json::from_slice::<PackImportBody>(request_body) {
            Ok(body) => body,
            Err(error) => return invalid_request(format!("invalid pack import: {error}")),
        };
        let response = self.service.execute(ServiceRequest::Change(ChangeRequest {
            project_dir: self.project_dir.clone(),
            actor: self.actor,
            preview: matches!(body.mode, PackImportMode::Review),
            import_text: Some(body.pack),
            only: body.only,
            map_paths: body.map_paths,
            allow_commands: body.allow_commands,
            ..ChangeRequest::default()
        }));
        if let Some(observer) = &self.observer {
            observer(&response);
        }
        Self::response(response)
    }
}

/// A selection only: ids and paths named in the rulebook. The server writes
/// no file and takes no file name, so nothing here is a path to write.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PackExportBody {
    only: Vec<String>,
    include_paths: bool,
    keep_paths: Vec<String>,
    with_files: Vec<String>,
    name: Option<String>,
    version: Option<String>,
}

impl PackExportBody {
    fn into_choice(self) -> crate::service::PackChoice {
        crate::service::PackChoice {
            only: self.only,
            include_paths: self.include_paths,
            keep_paths: self.keep_paths,
            with_files: self.with_files,
            name: self.name,
            version: self.version,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum PackImportMode {
    /// Report what the pack holds: nothing runs and nothing is written.
    Review,
    /// Write the drafts, and with consent the files.
    Apply,
}

/// An upload: the pack's text itself, never a path or a URL. The backend
/// sets who is asking, so a session an agent opened cannot consent.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PackImportBody {
    pack: String,
    mode: PackImportMode,
    #[serde(default)]
    only: Vec<String>,
    #[serde(default)]
    map_paths: Vec<String>,
    #[serde(default)]
    allow_commands: bool,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct DashboardInspectRequest {
    search: Option<String>,
    as_of: Option<String>,
    page_size: usize,
}

impl Default for DashboardInspectRequest {
    fn default() -> Self {
        Self {
            search: None,
            as_of: None,
            page_size: 100,
        }
    }
}

/// The one workflow the dashboard writes through: `wh change`, on the
/// rulebook file.
#[derive(Debug, Deserialize)]
#[serde(tag = "workflow", rename_all = "snake_case", deny_unknown_fields)]
enum DashboardCommand {
    Change {
        #[serde(default)]
        request_id: Option<String>,
        #[serde(default)]
        kind: Option<DashboardChangeKind>,
        #[serde(default)]
        record_id: Option<String>,
        #[serde(default)]
        content: Option<String>,
        #[serde(default)]
        definition: Option<Box<ChangeDefinition>>,
        /// A rule's fields one by one, as `wh change`'s rule flags give them.
        #[serde(default)]
        rule: Option<Box<RuleFields>>,
        /// Draft from a template (`wh change --template`), with its params.
        #[serde(default)]
        template: Option<String>,
        #[serde(default)]
        params: Vec<String>,
        #[serde(default)]
        rationale: Option<String>,
        #[serde(default)]
        preview: bool,
        #[serde(default)]
        accept: bool,
        #[serde(default)]
        withdraw: bool,
        #[serde(default)]
        retire: Option<String>,
        /// Write a rule even when its probe says it cannot be checked here.
        #[serde(default)]
        allow_unvalidated: bool,
        /// Compile rule drafts from prose pasted into the dashboard.
        #[serde(default)]
        from_text: Option<String>,
        /// Draft a rule from a flag: `<rule id>@<location>` or a fingerprint.
        #[serde(default)]
        from_finding: Option<String>,
        /// The principle the rule serves (`wh change --serves`).
        #[serde(default)]
        serves: Option<String>,
        /// The hierarchy's links (`wh change --campaign`, `--category`,
        /// `--owner`, `--yields-to`, `--status`, `--measure`).
        #[serde(default)]
        hierarchy: Option<Box<crate::service::HierarchyFields>>,
        /// Draft strict mode on or off (`wh change --require-served`).
        #[serde(default)]
        require_served: Option<bool>,
    },
}

impl DashboardCommand {
    /// The backend sets who is asking; a request body cannot claim it.
    fn into_service_request(
        self,
        project_dir: PathBuf,
        actor: crate::domain::ActorKind,
    ) -> ServiceRequest {
        let Self::Change {
            request_id,
            kind,
            record_id,
            content,
            definition,
            rule,
            template,
            params,
            rationale,
            preview,
            accept,
            withdraw,
            retire,
            allow_unvalidated,
            from_text,
            from_finding,
            serves,
            hierarchy,
            require_served,
        } = self;
        ServiceRequest::Change(ChangeRequest {
            project_dir,
            request_id,
            kind: kind.map(Into::into),
            record_id,
            content,
            definition,
            rule,
            template,
            params,
            rationale,
            preview,
            accept,
            withdraw,
            retire,
            actor,
            allow_unvalidated,
            serves,
            hierarchy,
            from_text,
            from_finding,
            require_served,
            // Everything else is in CLI_ONLY, with the reason.
            ..ChangeRequest::default()
        })
    }
}

/// The `ChangeRequest` fields a page's `POST /api/command` body sets, by the
/// same names `wh change` takes as flags.
pub const FORWARDED: &[&str] = &[
    "request_id",
    "kind",
    "record_id",
    "content",
    "definition",
    "rule",
    "template",
    "params",
    "rationale",
    "preview",
    "accept",
    "withdraw",
    "retire",
    "allow_unvalidated",
    "serves",
    "hierarchy",
    "from_text",
    "from_finding",
    "require_served",
];

/// The `ChangeRequest` fields the page does not send in `POST /api/command`,
/// each with the reason. A new field goes in `FORWARDED` or here; the parity
/// test fails until it does.
pub const CLI_ONLY: &[(&str, &str)] = &[
    (
        "project_dir",
        "fixed when the dashboard starts; a body never names a project",
    ),
    (
        "actor",
        "set by the backend from who opened the dashboard; a body cannot claim it",
    ),
    (
        "agent_reason",
        "the command line's reason for taking the caller for an agent",
    ),
    (
        "from_file",
        "a file on disk; the page pastes its text as from_text",
    ),
    (
        "from_diff",
        "reads a commit, a range or a patch file; the page has no history picker",
    ),
    (
        "findings",
        "a findings file on disk; the page names a finding by fingerprint",
    ),
    (
        "export_pack",
        "a path to write; the page downloads through POST /api/pack/export",
    ),
    (
        "include_paths",
        "with export_pack; the page sends it to POST /api/pack/export",
    ),
    (
        "principles",
        "a principle pack is written to disk; Share and import are frozen",
    ),
    (
        "import_pack",
        "a path or URL; the page uploads the text through POST /api/pack/import",
    ),
    (
        "import_text",
        "sent by POST /api/pack/import, not by POST /api/command",
    ),
    (
        "only",
        "with a pack; sent by POST /api/pack/export and /api/pack/import",
    ),
    (
        "keep_paths",
        "with export_pack; sent by POST /api/pack/export",
    ),
    (
        "with_files",
        "with export_pack; sent by POST /api/pack/export",
    ),
    (
        "pack_name",
        "with export_pack; sent by POST /api/pack/export",
    ),
    (
        "pack_version",
        "with export_pack; sent by POST /api/pack/export",
    ),
    ("map_paths", "with an import; sent by POST /api/pack/import"),
    (
        "allow_commands",
        "with an import; sent by POST /api/pack/import",
    ),
];

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DashboardChangeKind {
    #[serde(alias = "mission")]
    Purpose,
    Campaign,
    Category,
    Principle,
    Rule,
}

impl From<DashboardChangeKind> for ChangeKind {
    fn from(value: DashboardChangeKind) -> Self {
        match value {
            DashboardChangeKind::Purpose => Self::Purpose,
            DashboardChangeKind::Campaign => Self::Campaign,
            DashboardChangeKind::Category => Self::Category,
            DashboardChangeKind::Principle => Self::Principle,
            DashboardChangeKind::Rule => Self::Rule,
        }
    }
}

fn invalid_request(summary: String) -> BackendResponse {
    BackendResponse::json(
        400,
        &serde_json::json!({
            "schema": "whetstone.command-response.v1",
            "schema_version": 1,
            "request_id": "dashboard-invalid-request",
            "workflow": "dash",
            "state": "unknown",
            "summary": summary,
            "evidence": [],
            "blocking_questions": [],
            "permitted_actions": ["correct the bounded request and retry"],
            "data": {},
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Every field of `ChangeRequest`, by name. The pattern has no `..`, so
    /// adding a field to `ChangeRequest` stops this compiling until it is
    /// listed here, and the test below then asks where it goes.
    macro_rules! every_change_field {
        ($($field:ident),* $(,)?) => {{
            let ChangeRequest { $($field: _),* } = ChangeRequest::default();
            [$(stringify!($field)),*]
        }};
    }

    fn change_request_fields() -> Vec<&'static str> {
        every_change_field!(
            project_dir,
            request_id,
            kind,
            record_id,
            content,
            definition,
            rule,
            hierarchy,
            template,
            params,
            rationale,
            preview,
            accept,
            withdraw,
            retire,
            actor,
            agent_reason,
            allow_unvalidated,
            serves,
            from_text,
            from_file,
            from_finding,
            from_diff,
            findings,
            export_pack,
            include_paths,
            principles,
            import_pack,
            import_text,
            only,
            keep_paths,
            with_files,
            pack_name,
            pack_version,
            map_paths,
            allow_commands,
            require_served,
        )
        .to_vec()
    }

    #[test]
    fn every_change_field_is_forwarded_by_the_page_or_listed_as_cli_only() {
        let cli_only = CLI_ONLY.iter().map(|(field, _)| *field).collect::<Vec<_>>();
        for field in change_request_fields() {
            let forwarded = FORWARDED.contains(&field);
            let listed = cli_only.contains(&field);
            assert!(
                forwarded ^ listed,
                "ChangeRequest.{field} must be in exactly one of FORWARDED and CLI_ONLY"
            );
        }
        for field in FORWARDED.iter().chain(&cli_only) {
            assert!(
                change_request_fields().contains(field),
                "{field} is listed but ChangeRequest has no such field"
            );
        }
        assert!(CLI_ONLY.iter().all(|(_, reason)| !reason.is_empty()));
    }

    #[test]
    fn every_forwarded_field_reaches_the_change_request() {
        let body = serde_json::json!({
            "workflow": "change",
            "request_id": "parity",
            "kind": "rule",
            "record_id": "rule.parity",
            "content": "Parity.",
            "definition": {"type": "rule", "strength": "should", "enforcer": {"kind": "test", "command": "true"}},
            "rule": {"strength": "must", "paths": ["src/**"]},
            "template": "naming",
            "params": ["kind=function"],
            "rationale": "Why.",
            "preview": true,
            "accept": true,
            "withdraw": true,
            "retire": "rule.parity",
            "allow_unvalidated": true,
            "serves": "principle.parity",
            "hierarchy": {"campaign": "campaign.parity"},
            "from_text": "Code must be formatted.",
            "from_finding": "rule.parity@src/lib.rs",
            "require_served": true,
        });
        let sent = body
            .as_object()
            .expect("object")
            .keys()
            .filter(|key| *key != "workflow")
            .cloned()
            .collect::<std::collections::BTreeSet<_>>();
        let expected = FORWARDED
            .iter()
            .map(|field| field.to_string())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(sent, expected, "the body sets every forwarded field");
        let command: DashboardCommand = serde_json::from_value(body).expect("a valid body");
        let ServiceRequest::Change(request) =
            command.into_service_request(PathBuf::from("."), crate::domain::ActorKind::Person)
        else {
            panic!("the page writes only through wh change");
        };
        let debug = format!("{request:?}");
        for (field, shown) in [
            ("request_id", "request_id: Some(\"parity\")"),
            ("kind", "kind: Some(Rule)"),
            ("record_id", "record_id: Some(\"rule.parity\")"),
            ("content", "content: Some(\"Parity.\")"),
            ("definition", "definition: Some("),
            ("rule", "rule: Some("),
            ("template", "template: Some(\"naming\")"),
            ("params", "params: [\"kind=function\"]"),
            ("rationale", "rationale: Some(\"Why.\")"),
            ("preview", "preview: true"),
            ("accept", "accept: true"),
            ("withdraw", "withdraw: true"),
            ("retire", "retire: Some(\"rule.parity\")"),
            ("allow_unvalidated", "allow_unvalidated: true"),
            ("serves", "serves: Some(\"principle.parity\")"),
            ("hierarchy", "hierarchy: Some("),
            ("from_text", "from_text: Some("),
            ("from_finding", "from_finding: Some("),
            ("require_served", "require_served: Some(true)"),
        ] {
            assert!(FORWARDED.contains(&field));
            assert!(debug.contains(shown), "{field} was dropped: {debug}");
        }
    }

    fn observed_backend() -> (CommandDashboardBackend, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let backend = CommandDashboardBackend::new(std::env::temp_dir(), None).observed(Arc::new(
            move |response: &ServiceResponse| {
                sink.lock()
                    .expect("observer lock")
                    .push(response.workflow.clone());
            },
        ));
        (backend, seen)
    }

    #[test]
    fn the_observer_sees_mutations_but_not_inspections_or_rejected_bodies() {
        let (backend, seen) = observed_backend();
        backend.inspect(b"");
        assert!(
            seen.lock().expect("observer lock").is_empty(),
            "inspections are not reported"
        );
        let rejected = backend.mutate(b"{\"workflow\":\"nope\"}");
        assert_eq!(rejected.status, 400);
        assert!(
            seen.lock().expect("observer lock").is_empty(),
            "rejected bodies never reach the service"
        );
        backend.mutate(b"{\"workflow\":\"change\",\"withdraw\":true}");
        assert_eq!(seen.lock().expect("observer lock").as_slice(), ["change"]);
    }
}
