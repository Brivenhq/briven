//! A GitHub-shaped fixture for the `contracts/github-api` pack.
//!
//! This is a small, fake, in-memory imitation of the few GitHub REST
//! endpoints the pack calls. Request and response shapes were written from
//! memory of GitHub's public REST API reference, without opening it; nothing
//! here was recorded from, or checked against, GitHub.
//! It exists so the pack can be run, and can be seen to fail, without a token
//! and without a network.
//!
//! Imitated behavior:
//!
//! - A `User-Agent` header is required (403 without one).
//! - `Authorization: Bearer <token>` is required, and the token must start
//!   like a GitHub token (`github_pat_`, `ghp_`, `gho_`, `ghu_`, `ghs_` or
//!   `ghr_`). Only the prefix is inspected. The value is never stored, logged
//!   or echoed. Anything else is a 401 `Bad credentials`.
//! - `X-GitHub-Api-Version`, when sent, must be `2022-11-28` (400 otherwise).
//! - There is one user, [`LOGIN`], who owns one repository, [`REPOSITORY`].
//!   Every other owner or repository is a 404.
//! - `POST` bodies are JSON objects of at most 64 KiB. Creating an issue, a
//!   comment or a label answers 201. Every other successful request answers
//!   200.
//! - Adding a label to an issue creates the label in the repository when it
//!   does not exist, and leaves the issue unchanged when it already has it.
//! - Lists are bare JSON arrays, with `per_page` (1 to 100, default 30) and
//!   `page` (from 1). A page past the end is an empty array. Issues are
//!   listed newest first; comments, and the labels of an issue, oldest first.
//! - An issue's `comments` field is the number of its comments.
//! - Errors are `{"message": ..., "documentation_url": ..., "status": ...}`
//!   with fixed text, and a validation error is a 422 with an `errors` array.
//!   No error contains request data. Two answers are plain text instead: the
//!   403 for a missing `User-Agent`, and the 413 that the server library
//!   gives a longer body before the fixture sees the request.
//!
//! The fixture is stricter than GitHub in places: a query parameter or a body
//! field it does not implement is a 422, so that a contract cannot pass here
//! by sending something the fixture ignores.
//!
//! Each [`GithubFault`] breaks exactly one behavior while keeping the HTTP
//! status and the JSON shape, so a contract fails only in the mode that breaks
//! what it checks. State is bounded: at most [`MAX_OBJECTS`] issues, labels
//! and comments each, none of them larger than one request body, and at most
//! [`MAX_OBJECTS`] labels on an issue. The security review of this module
//! filled an instance to every bound with the largest bodies and measured
//! about 100 MiB of memory.

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    Json, Router,
};
use serde_json::{json, Map, Value};
use std::sync::{Arc, Mutex};

use crate::stripe::parse_pairs;

/// Most issues, labels and comments an instance keeps, of each kind.
pub const MAX_OBJECTS: usize = 512;
/// Longest request body in bytes. The longest text an object can hold, an
/// issue's or a comment's body, is shorter than this.
pub const MAX_BODY_BYTES: usize = 64 * 1024;
/// The login of the fixture's only user. It is what `GET /user` returns and
/// the only owner a repository path may name.
pub const LOGIN: &str = "briven-mock";
/// The fixture's only repository.
pub const REPOSITORY: &str = "briven-contract-test";
/// The API version the fixture answers for.
pub const API_VERSION: &str = "2022-11-28";

const API: &str = "https://api.github.com";
const SITE: &str = "https://github.com";
/// What a token for GitHub's API starts with.
const TOKEN_PREFIXES: &[&str] = &["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"];
const USER_ID: u64 = 3_000_000_001;
/// The fake ID of the first object; each later object adds one.
const FIRST_ID: u64 = 3_100_000_000;
const DEFAULT_PER_PAGE: usize = 30;
const MAX_PER_PAGE: usize = 100;
const MAX_TITLE_CHARS: usize = 256;
const MAX_LABEL_CHARS: usize = 50;
const MAX_DESCRIPTION_CHARS: usize = 100;
/// The color GitHub gives a label that was created by naming it on an issue.
const DEFAULT_COLOR: &str = "ededed";

/// The one behavior a GitHub-shaped instance breaks, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GithubFault {
    /// Every imitated behavior is correct.
    None,
    /// Retrieving an issue returns its title without the last character.
    TitleDrift,
    /// Adding a label that an issue already has puts it on the issue again.
    LabelDuplicates,
    /// An issue's `comments` field is one less than the comments it has.
    CommentCountDrift,
    /// Every page after the first starts one item too late, so the item that
    /// should open it is on no page.
    PageGap,
}

/// A fixed, GitHub-shaped error. It never contains request data.
struct Failure {
    status: StatusCode,
    message: &'static str,
    /// What a validation error says about the field it refuses.
    error: Option<Invalid>,
}

/// The one entry of a validation error's `errors` array.
struct Invalid {
    resource: &'static str,
    code: &'static str,
    field: &'static str,
}

impl Failure {
    fn new(status: StatusCode, message: &'static str) -> Self {
        Self {
            status,
            message,
            error: None,
        }
    }

    fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "Not Found")
    }

    /// A field that is missing, has the wrong type or is out of range.
    fn invalid(resource: &'static str, code: &'static str, field: &'static str) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            message: "Validation Failed",
            error: Some(Invalid {
                resource,
                code,
                field,
            }),
        }
    }

    /// A request GitHub may accept and this fixture does not imitate.
    fn unsupported() -> Self {
        let message = "The fixture does not implement this parameter or field.";
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, message)
    }

    fn malformed() -> Self {
        Self::new(StatusCode::BAD_REQUEST, "Problems parsing JSON")
    }

    fn full() -> Self {
        let message = "The fixture holds no more objects; restart it.";
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, message)
    }

    fn internal() -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "The fixture failed.")
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let mut body = json!({
            "message": self.message,
            "documentation_url": "https://docs.github.com/rest",
            "status": self.status.as_u16().to_string()
        });
        if let Some(error) = self.error {
            body["errors"] = json!([{
                "resource": error.resource,
                "code": error.code,
                "field": error.field
            }]);
        }
        (self.status, Json(body)).into_response()
    }
}

/// Decoded query parameters. Each handler takes the ones it implements;
/// whatever is left is a parameter the fixture does not implement.
struct Query(Vec<(String, String)>);

impl Query {
    fn take(&mut self, name: &str) -> Option<String> {
        let index = self.0.iter().position(|(key, _)| key == name)?;
        Some(self.0.remove(index).1)
    }

    fn finish(self) -> Result<(), Failure> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Failure::unsupported())
        }
    }
}

/// The fields of a JSON request body, taken one by one like [`Query`].
struct Fields(Map<String, Value>);

impl Fields {
    fn parse(body: &[u8]) -> Result<Self, Failure> {
        match serde_json::from_slice(body) {
            Ok(Value::Object(fields)) => Ok(Self(fields)),
            Ok(_) => Err(Failure::unsupported()),
            Err(_) => Err(Failure::malformed()),
        }
    }

    /// A field that is absent or `null` is `None`.
    fn take(&mut self, name: &str) -> Option<Value> {
        self.0.remove(name).filter(|value| !value.is_null())
    }

    fn finish(self) -> Result<(), Failure> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Failure::unsupported())
        }
    }
}

struct Issue {
    number: u64,
    serial: u64,
    title: String,
    body: Option<String>,
    /// The names of its labels, in the order they were added. A healthy
    /// fixture holds each name once.
    labels: Vec<String>,
}

struct Label {
    serial: u64,
    name: String,
    color: String,
    description: Option<String>,
}

struct Comment {
    serial: u64,
    issue: u64,
    body: String,
}

#[derive(Default)]
struct Store {
    /// Objects created so far, of every kind. IDs and timestamps derive from it.
    serial: u64,
    issues: Vec<Issue>,
    labels: Vec<Label>,
    comments: Vec<Comment>,
}

impl Store {
    /// The serial number of the next object of a kind that holds `kind`
    /// objects so far.
    fn next(&mut self, kind: usize) -> Result<u64, Failure> {
        if kind >= MAX_OBJECTS {
            return Err(Failure::full());
        }
        self.serial = self.serial.checked_add(1).ok_or_else(Failure::internal)?;
        Ok(self.serial)
    }

    fn issue(&self, number: &str) -> Result<&Issue, Failure> {
        let number = decimal(number).ok_or_else(Failure::not_found)?;
        let found = self.issues.iter().find(|issue| issue.number == number);
        found.ok_or_else(Failure::not_found)
    }

    /// The repository's label of this name. Names differ by more than case.
    fn label(&self, name: &str) -> Option<&Label> {
        self.labels
            .iter()
            .find(|label| label.name.eq_ignore_ascii_case(name))
    }

    /// The repository's names for `names`, each once and in order. A label
    /// that does not exist is created, as GitHub does when a label is named
    /// on an issue. If there is no room for all of them, none is created.
    fn labels_named(&mut self, names: &[String]) -> Result<Vec<String>, Failure> {
        let mut missing: Vec<&str> = Vec::new();
        for name in names {
            let listed = missing.iter().any(|new| new.eq_ignore_ascii_case(name));
            if self.label(name).is_none() && !listed {
                missing.push(name);
            }
        }
        if self.labels.len() + missing.len() > MAX_OBJECTS {
            return Err(Failure::full());
        }
        for name in missing {
            let serial = self.next(self.labels.len())?;
            self.labels.push(Label {
                serial,
                name: name.to_owned(),
                color: DEFAULT_COLOR.to_owned(),
                description: None,
            });
        }
        let mut resolved: Vec<String> = Vec::new();
        for name in names {
            let label = self.label(name).ok_or_else(Failure::internal)?;
            if !resolved.contains(&label.name) {
                resolved.push(label.name.clone());
            }
        }
        Ok(resolved)
    }
}

#[derive(Clone)]
struct Fixture {
    store: Arc<Mutex<Store>>,
    fault: GithubFault,
}

/// The routes of the GitHub-shaped fixture, with fresh state.
pub(crate) fn router(fault: GithubFault) -> Router {
    Router::new()
        .fallback(handle)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(Fixture {
            store: Arc::default(),
            fault,
        })
}

async fn handle(
    State(state): State<Fixture>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // GitHub is remembered to answer a request without a User-Agent with
    // text, not JSON.
    let agent = headers.get(header::USER_AGENT);
    if agent.is_none_or(|value| value.is_empty()) {
        let text = "Request forbidden by administrative rules. \
                    Please make sure your request has a User-Agent header.\n";
        return (StatusCode::FORBIDDEN, text).into_response();
    }
    match respond(&state, &method, &uri, &headers, &body) {
        Ok((status, body)) => (status, Json(body)).into_response(),
        Err(failure) => failure.into_response(),
    }
}

fn respond(
    state: &Fixture,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(StatusCode, Value), Failure> {
    authorize(headers)?;
    if let Some(version) = headers.get("x-github-api-version") {
        if version.as_bytes() != API_VERSION.as_bytes() {
            let message = "The fixture answers for one API version only.";
            return Err(Failure::new(StatusCode::BAD_REQUEST, message));
        }
    }
    let query = parse_pairs(uri.query().unwrap_or("")).ok_or_else(Failure::unsupported)?;
    let query = Query(query);
    let segments: Vec<&str> = uri.path().split('/').skip(1).collect();
    let mut store = state.store.lock().map_err(|_| Failure::internal())?;
    route(&mut store, state.fault, method, &segments, query, body)
}

fn route(
    store: &mut Store,
    fault: GithubFault,
    method: &Method,
    segments: &[&str],
    query: Query,
    body: &[u8],
) -> Result<(StatusCode, Value), Failure> {
    let ok = |body: Value| Ok((StatusCode::OK, body));
    let created = |body: Value| Ok((StatusCode::CREATED, body));
    if let ("GET", ["user"]) = (method.as_str(), segments) {
        query.finish()?;
        return ok(account());
    }
    let ["repos", owner, repository, rest @ ..] = segments else {
        return Err(Failure::not_found());
    };
    if !owner.eq_ignore_ascii_case(LOGIN) || !repository.eq_ignore_ascii_case(REPOSITORY) {
        return Err(Failure::not_found());
    }
    // Only a route that creates something reads the request body.
    match (method.as_str(), rest) {
        ("POST", ["issues"]) => {
            query.finish()?;
            created(create_issue(store, fault, Fields::parse(body)?)?)
        }
        ("GET", ["issues"]) => list_issues(store, fault, query).and_then(ok),
        ("GET", ["issues", number]) => {
            query.finish()?;
            let mut issue = issue_view(store.issue(number)?, store, fault);
            if fault == GithubFault::TitleDrift {
                let title = issue["title"].as_str().unwrap_or_default();
                let mut shorter = title.chars();
                shorter.next_back();
                issue["title"] = json!(shorter.as_str());
            }
            ok(issue)
        }
        ("POST", ["issues", number, "labels"]) => {
            query.finish()?;
            add_labels(store, fault, number, Fields::parse(body)?).and_then(ok)
        }
        ("GET", ["issues", number, "labels"]) => {
            let names = page(&store.issue(number)?.labels, query, fault)?;
            let labels = names.iter().filter_map(|name| store.label(name));
            ok(Value::Array(labels.map(label_view).collect()))
        }
        ("POST", ["issues", number, "comments"]) => {
            query.finish()?;
            created(create_comment(store, number, Fields::parse(body)?)?)
        }
        ("GET", ["issues", number, "comments"]) => {
            let issue = store.issue(number)?.number;
            let of_issue = store.comments.iter().filter(|c| c.issue == issue);
            let comments: Vec<&Comment> = of_issue.collect();
            let listed = page(&comments, query, fault)?;
            ok(Value::Array(
                listed.iter().map(|c| comment_view(c)).collect(),
            ))
        }
        ("POST", ["labels"]) => {
            query.finish()?;
            created(create_label(store, Fields::parse(body)?)?)
        }
        _ => Err(Failure::not_found()),
    }
}

/// A string field of at least one and at most `longest` characters.
fn text(
    value: Option<Value>,
    longest: usize,
    resource: &'static str,
    field: &'static str,
) -> Result<String, Failure> {
    let Some(value) = value else {
        return Err(Failure::invalid(resource, "missing_field", field));
    };
    let text = value.as_str().filter(|text| {
        let length = text.chars().count();
        (1..=longest).contains(&length)
    });
    let text = text.ok_or(Failure::invalid(resource, "invalid", field))?;
    Ok(text.to_owned())
}

/// A field that holds a list of label names.
fn names(value: Option<Value>, resource: &'static str) -> Result<Vec<String>, Failure> {
    let invalid = || Failure::invalid(resource, "invalid", "labels");
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value.as_array().ok_or_else(invalid)?;
    let name = |item: &Value| text(Some(item.clone()), MAX_LABEL_CHARS, resource, "labels");
    items.iter().map(name).collect()
}

fn create_issue(
    store: &mut Store,
    fault: GithubFault,
    mut fields: Fields,
) -> Result<Value, Failure> {
    let title = text(fields.take("title"), MAX_TITLE_CHARS, "Issue", "title")?;
    let body = match fields.take("body") {
        Some(Value::String(body)) => Some(body),
        Some(_) => return Err(Failure::invalid("Issue", "invalid", "body")),
        None => None,
    };
    let labels = names(fields.take("labels"), "Issue")?;
    fields.finish()?;
    if store.issues.len() >= MAX_OBJECTS {
        return Err(Failure::full());
    }
    let named = store.labels_named(&labels)?;
    let serial = store.next(store.issues.len())?;
    let number = u64::try_from(store.issues.len()).map_err(|_| Failure::internal())? + 1;
    store.issues.push(Issue {
        number,
        serial,
        title,
        body,
        labels: named,
    });
    let issue = store.issues.last().ok_or_else(Failure::internal)?;
    Ok(issue_view(issue, store, fault))
}

fn add_labels(
    store: &mut Store,
    fault: GithubFault,
    number: &str,
    mut fields: Fields,
) -> Result<Value, Failure> {
    let number = store.issue(number)?.number;
    let Some(labels) = fields.take("labels") else {
        return Err(Failure::invalid("Label", "missing_field", "labels"));
    };
    let labels = names(Some(labels), "Label")?;
    fields.finish()?;
    let named = store.labels_named(&labels)?;
    let issue = store.issues.iter_mut().find(|issue| issue.number == number);
    let issue = issue.ok_or_else(Failure::internal)?;
    for name in named {
        let already = issue.labels.contains(&name);
        let room = issue.labels.len() < MAX_OBJECTS;
        if room && (!already || fault == GithubFault::LabelDuplicates) {
            issue.labels.push(name);
        }
    }
    let issue = store.issues.iter().find(|issue| issue.number == number);
    let issue = issue.ok_or_else(Failure::internal)?;
    Ok(Value::Array(labels_of(issue, store)))
}

fn create_comment(store: &mut Store, number: &str, mut fields: Fields) -> Result<Value, Failure> {
    let issue = store.issue(number)?.number;
    let body = text(fields.take("body"), usize::MAX, "IssueComment", "body")?;
    fields.finish()?;
    let serial = store.next(store.comments.len())?;
    let comment = Comment {
        serial,
        issue,
        body,
    };
    let view = comment_view(&comment);
    store.comments.push(comment);
    Ok(view)
}

fn create_label(store: &mut Store, mut fields: Fields) -> Result<Value, Failure> {
    let name = text(fields.take("name"), MAX_LABEL_CHARS, "Label", "name")?;
    let color = match fields.take("color") {
        Some(Value::String(color)) => color,
        Some(_) => return Err(Failure::invalid("Label", "invalid", "color")),
        None => DEFAULT_COLOR.to_owned(),
    };
    if color.len() != 6 || !color.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure::invalid("Label", "invalid", "color"));
    }
    let description = match fields.take("description") {
        Some(Value::String(text)) if text.chars().count() <= MAX_DESCRIPTION_CHARS => Some(text),
        Some(_) => return Err(Failure::invalid("Label", "invalid", "description")),
        None => None,
    };
    fields.finish()?;
    if store.label(&name).is_some() {
        return Err(Failure::invalid("Label", "already_exists", "name"));
    }
    let serial = store.next(store.labels.len())?;
    let label = Label {
        serial,
        name,
        color: color.to_ascii_lowercase(),
        description,
    };
    let view = label_view(&label);
    store.labels.push(label);
    Ok(view)
}

fn list_issues(store: &Store, fault: GithubFault, mut query: Query) -> Result<Value, Failure> {
    // Every issue of the fixture is open.
    let open = match query.take("state").as_deref() {
        Some("open" | "all") | None => true,
        Some("closed") => false,
        Some(_) => return Err(Failure::unsupported()),
    };
    let wanted = query.take("labels").unwrap_or_default();
    let wanted: Vec<&str> = wanted.split(',').filter(|name| !name.is_empty()).collect();
    if !matches!(query.take("sort").as_deref(), Some("created") | None) {
        return Err(Failure::unsupported());
    }
    let newest_first = match query.take("direction").as_deref() {
        Some("desc") | None => true,
        Some("asc") => false,
        Some(_) => return Err(Failure::unsupported()),
    };
    let has_all = |issue: &&Issue| {
        let has = |name: &&str| {
            issue
                .labels
                .iter()
                .any(|own| own.eq_ignore_ascii_case(name))
        };
        open && wanted.iter().all(has)
    };
    let mut issues: Vec<&Issue> = store.issues.iter().filter(has_all).collect();
    if newest_first {
        issues.reverse();
    }
    // Only the issues of the page are written out.
    let listed = page(&issues, query, fault)?;
    let views = listed.iter().map(|issue| issue_view(issue, store, fault));
    Ok(Value::Array(views.collect()))
}

/// A number written in decimal digits only: no sign, no space and no
/// leading zero, so that a number has one spelling.
fn decimal(raw: &str) -> Option<u64> {
    let plain = raw.bytes().all(|byte| byte.is_ascii_digit());
    let padded = raw.len() > 1 && raw.starts_with('0');
    if plain && !padded {
        raw.parse().ok()
    } else {
        None
    }
}

/// One page of `items`, which are already in list order.
fn page<T>(items: &[T], mut query: Query, fault: GithubFault) -> Result<&[T], Failure> {
    let number = |raw: Option<String>, default: usize, most: usize| match raw {
        Some(raw) => {
            let number = decimal(&raw).and_then(|number| usize::try_from(number).ok());
            number
                .filter(|number| (1..=most).contains(number))
                .ok_or_else(Failure::unsupported)
        }
        None => Ok(default),
    };
    let per_page = number(query.take("per_page"), DEFAULT_PER_PAGE, MAX_PER_PAGE)?;
    let page = number(query.take("page"), 1, usize::MAX)?;
    query.finish()?;
    let mut start = (page - 1).saturating_mul(per_page);
    if fault == GithubFault::PageGap && page > 1 {
        start = start.saturating_add(1);
    }
    let rest = items.get(start..).unwrap_or(&[]);
    Ok(rest.get(..per_page).unwrap_or(rest))
}

/// The fake time at which object number `serial` was created.
fn time(serial: u64) -> String {
    let second = serial % 86_400;
    let (hour, minute, second) = (second / 3600, second / 60 % 60, second % 60);
    format!("2026-01-01T{hour:02}:{minute:02}:{second:02}Z")
}

fn repository_url() -> String {
    format!("{API}/repos/{LOGIN}/{REPOSITORY}")
}

/// The fixture's user, as other objects embed it.
fn user() -> Value {
    json!({
        "login": LOGIN,
        "id": USER_ID,
        "node_id": "U_mock000000",
        "avatar_url": format!("https://avatars.githubusercontent.com/u/{USER_ID}?v=4"),
        "gravatar_id": "",
        "url": format!("{API}/users/{LOGIN}"),
        "html_url": format!("{SITE}/{LOGIN}"),
        "type": "User",
        "site_admin": false
    })
}

/// The fixture's user, as `GET /user` returns it.
fn account() -> Value {
    let mut account = user();
    let more = json!({
        "name": null,
        "company": null,
        "blog": "",
        "location": null,
        "email": null,
        "hireable": null,
        "bio": null,
        "public_repos": 1,
        "public_gists": 0,
        "followers": 0,
        "following": 0,
        "created_at": time(0),
        "updated_at": time(0)
    });
    if let (Some(account), Value::Object(more)) = (account.as_object_mut(), more) {
        account.extend(more);
    }
    account
}

fn issue_view(issue: &Issue, store: &Store, fault: GithubFault) -> Value {
    let url = format!("{}/issues/{}", repository_url(), issue.number);
    let mut comments = store
        .comments
        .iter()
        .filter(|comment| comment.issue == issue.number)
        .count();
    if fault == GithubFault::CommentCountDrift {
        comments = comments.saturating_sub(1);
    }
    json!({
        "url": url,
        "repository_url": repository_url(),
        "labels_url": format!("{url}/labels{{/name}}"),
        "comments_url": format!("{url}/comments"),
        "events_url": format!("{url}/events"),
        "html_url": format!("{SITE}/{LOGIN}/{REPOSITORY}/issues/{}", issue.number),
        "id": FIRST_ID + issue.serial,
        "node_id": format!("I_mock{:06}", issue.serial),
        "number": issue.number,
        "title": issue.title,
        "user": user(),
        "labels": labels_of(issue, store),
        "state": "open",
        "locked": false,
        "assignee": null,
        "assignees": [],
        "milestone": null,
        "comments": comments,
        "created_at": time(issue.serial),
        "updated_at": time(issue.serial),
        "closed_at": null,
        "author_association": "OWNER",
        "active_lock_reason": null,
        "body": issue.body,
        "closed_by": null,
        "timeline_url": format!("{url}/timeline"),
        "performed_via_github_app": null,
        "state_reason": null
    })
}

/// The labels of an issue, in the order they were added.
fn labels_of(issue: &Issue, store: &Store) -> Vec<Value> {
    let labels = issue.labels.iter().filter_map(|name| store.label(name));
    labels.map(label_view).collect()
}

fn label_view(label: &Label) -> Value {
    json!({
        "id": FIRST_ID + label.serial,
        "node_id": format!("LA_mock{:06}", label.serial),
        "url": format!("{}/labels/{}", repository_url(), encoded(&label.name)),
        "name": label.name,
        "color": label.color,
        "default": false,
        "description": label.description
    })
}

fn comment_view(comment: &Comment) -> Value {
    let id = FIRST_ID + comment.serial;
    let issue = comment.issue;
    json!({
        "url": format!("{}/issues/comments/{id}", repository_url()),
        "html_url": format!("{SITE}/{LOGIN}/{REPOSITORY}/issues/{issue}#issuecomment-{id}"),
        "issue_url": format!("{}/issues/{issue}", repository_url()),
        "id": id,
        "node_id": format!("IC_mock{:06}", comment.serial),
        "user": user(),
        "created_at": time(comment.serial),
        "updated_at": time(comment.serial),
        "author_association": "OWNER",
        "body": comment.body,
        "performed_via_github_app": null
    })
}

/// A label name as one path segment of a URL.
fn encoded(name: &str) -> String {
    let mut out = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Requires a bearer credential shaped like a GitHub token. Only the prefix
/// is inspected; the value is not kept.
fn authorize(headers: &HeaderMap) -> Result<(), Failure> {
    let value = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    let token = value.and_then(|value| value.strip_prefix("Bearer "));
    let shaped = |token: &&str| {
        TOKEN_PREFIXES
            .iter()
            .any(|prefix| token.starts_with(prefix))
    };
    match token.filter(shaped) {
        Some(_) => Ok(()),
        None => Err(Failure::new(StatusCode::UNAUTHORIZED, "Bad credentials")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_bearer_tokens_with_a_github_prefix_are_authorized() {
        let with = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::AUTHORIZATION, value.parse().expect("header value"));
            authorize(&headers).is_ok()
        };
        for prefix in TOKEN_PREFIXES {
            assert!(with(&format!("Bearer {prefix}fixture")), "{prefix}");
        }
        for refused in [
            "github_pat_fixture",
            "token ghp_fixture",
            "Basic ghp_fixture",
            "bearer ghp_fixture",
            "Bearer GHP_fixture",
            "Bearer gh_fixture",
            "Bearer ghx_fixture",
            "Bearer xghp_fixture",
            "Bearer sk_test_fixture",
            "Bearer ",
        ] {
            assert!(!with(refused), "{refused}");
        }
        assert!(authorize(&HeaderMap::new()).is_err());
    }

    #[test]
    fn a_page_is_a_slice_and_the_gap_skips_one_item_after_the_first_page() {
        let items: Vec<Value> = (1..=5).map(|n| json!(n)).collect();
        let at = |per_page: &str, number: &str, fault: GithubFault| {
            let query = Query(vec![
                ("per_page".to_owned(), per_page.to_owned()),
                ("page".to_owned(), number.to_owned()),
            ]);
            let page = page(&items, query, fault).ok();
            page.map(|page| Value::Array(page.to_vec()))
        };
        let healthy = GithubFault::None;
        assert_eq!(at("2", "1", healthy), Some(json!([1, 2])));
        assert_eq!(at("2", "2", healthy), Some(json!([3, 4])));
        assert_eq!(at("2", "3", healthy), Some(json!([5])));
        assert_eq!(at("2", "4", healthy), Some(json!([])));
        assert_eq!(at("100", "1", healthy), Some(json!([1, 2, 3, 4, 5])));
        let gap = GithubFault::PageGap;
        assert_eq!(at("2", "1", gap), Some(json!([1, 2])));
        assert_eq!(at("2", "2", gap), Some(json!([4, 5])));
        assert_eq!(at("2", "3", gap), Some(json!([])));
        for (per_page, number) in [
            ("0", "1"),
            ("101", "1"),
            ("x", "1"),
            ("", "1"),
            ("+2", "1"),
            ("02", "1"),
            (" 2", "1"),
            ("2", "0"),
            ("2", "-1"),
            ("2", "+1"),
            ("2", "01"),
            ("2", "1.0"),
        ] {
            assert_eq!(at(per_page, number, healthy), None, "{per_page} {number}");
        }
        let huge = usize::MAX.to_string();
        assert_eq!(at("100", &huge, healthy), Some(json!([])));
        // Without parameters: the first 30.
        let many: Vec<Value> = (1..=31).map(|n| json!(n)).collect();
        let first = page(&many, Query(Vec::new()), healthy).ok();
        assert_eq!(first.map(<[Value]>::len), Some(30));
        // A parameter the fixture does not implement.
        let query = Query(vec![("since".to_owned(), "2026".to_owned())]);
        assert!(page(&items, query, healthy).is_err());
    }

    #[test]
    fn a_number_has_one_spelling() {
        assert_eq!(decimal("0"), Some(0));
        assert_eq!(decimal("7"), Some(7));
        assert_eq!(decimal("120"), Some(120));
        assert_eq!(decimal("18446744073709551615"), Some(u64::MAX));
        for refused in [
            "",
            "+7",
            "-7",
            "07",
            "00",
            " 7",
            "7 ",
            "7.0",
            "0x7",
            "seven",
            "18446744073709551616",
        ] {
            assert_eq!(decimal(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn times_and_label_urls_are_well_formed() {
        assert_eq!(time(0), "2026-01-01T00:00:00Z");
        assert_eq!(time(3_725), "2026-01-01T01:02:05Z");
        assert_eq!(time(86_399), "2026-01-01T23:59:59Z");
        assert_eq!(time(86_400), "2026-01-01T00:00:00Z");
        assert_eq!(encoded("briven-contract-check"), "briven-contract-check");
        assert_eq!(
            encoded("good first issue/é"),
            "good%20first%20issue%2F%C3%A9"
        );
    }
}
