//! The judge's fake identity providers: an OpenID Connect issuer (discovery,
//! JWKS, authorization, token and userinfo endpoints) and a GitHub-like
//! provider (authorize, token, user, emails). Each runs on its own loopback
//! port. Who signs in is the provider account named by the `judge_user`
//! cookie the judge's browser holds for the provider; each account says what
//! the provider reports about it and how its ID token is spoiled, if at all.

use std::collections::HashMap;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::http::{self, Request, Response, Server, Url};
use crate::jwt::{self, pkce_challenge, random_id, SigningKey};
use crate::setup::Setup;
use crate::time::system_now;

/// How the OIDC provider spoils the ID token it issues for an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TokenFault {
    #[default]
    None,
    WrongNonce,
    NoNonce,
    BadSignature,
    AlgNone,
    WrongIssuer,
    WrongAudience,
    Expired,
}

#[derive(Clone, Debug)]
pub struct GhEmail {
    pub email: String,
    pub primary: bool,
    pub verified: bool,
}

/// An account at a fake provider.
#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub sub: String,
    pub name: String,
    /// OIDC `email`; for GitHub, the public email on `/user`.
    pub email: Option<String>,
    /// OIDC `email_verified`; `None` leaves the claim out.
    pub email_verified: Option<bool>,
    /// GitHub `/user/emails`.
    pub gh_emails: Vec<GhEmail>,
    pub fault: TokenFault,
    /// The person declines at the provider: the redirect carries `error`.
    pub deny: bool,
}

impl Profile {
    pub fn oidc(email: &str, verified: bool) -> Profile {
        Profile {
            sub: random_id(12),
            name: format!("Judge {}", email.split('@').next().unwrap_or("user")),
            email: Some(email.to_owned()),
            email_verified: Some(verified),
            ..Default::default()
        }
    }
    pub fn github(email: &str, verified: bool) -> Profile {
        Profile {
            sub: (100_000
                + u64::from_le_bytes(jwt::random_bytes(8).try_into().unwrap_or([0; 8]))
                    % 900_000_000)
                .to_string(),
            name: format!("Judge {}", email.split('@').next().unwrap_or("user")),
            email: Some(email.to_owned()),
            email_verified: None,
            gh_emails: vec![GhEmail {
                email: email.to_owned(),
                primary: true,
                verified,
            }],
            ..Default::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Oidc,
    Github,
}

/// One authorization request as the provider saw it, and what became of the
/// code it issued.
#[derive(Clone, Debug)]
pub struct Grant {
    pub kind: Kind,
    pub profile: String,
    pub client_id: String,
    pub redirect_uri: String,
    pub state: Option<String>,
    pub nonce: Option<String>,
    pub challenge: Option<String>,
    pub method: Option<String>,
    pub used: bool,
    /// Filled when the code is redeemed.
    pub redeemed: Option<Redemption>,
}

#[derive(Clone, Debug)]
pub struct Redemption {
    pub verifier_sent: bool,
    pub accepted: bool,
    pub error: Option<String>,
}

#[derive(Default)]
struct State {
    profiles: HashMap<String, Profile>,
    codes: HashMap<String, Grant>,
    order: Vec<String>,
    access: HashMap<String, String>,
    issued: Vec<String>,
    offset: i64,
}

pub struct Idp {
    pub setup: Setup,
    key: SigningKey,
    rogue: SigningKey,
    state: Mutex<State>,
}

pub struct Providers {
    pub idp: Arc<Idp>,
    _oidc: Server,
    _github: Server,
}

impl Providers {
    /// Starts both providers on the ports `setup` names.
    pub fn start(setup: &Setup) -> Result<Providers, String> {
        let bind = |port: u16, what: &str| {
            TcpListener::bind(format!("{}:{port}", setup.provider_host))
                .map_err(|e| format!("cannot listen on the {what} port {port}: {e}"))
        };
        Providers::serve(
            setup,
            bind(setup.oidc_port, "OIDC")?,
            bind(setup.github_port, "GitHub")?,
        )
    }

    /// Starts both providers on listeners already bound to the ports `setup`
    /// names.
    pub fn serve(
        setup: &Setup,
        oidc: TcpListener,
        github: TcpListener,
    ) -> Result<Providers, String> {
        // A key id of its own per run, so a server that cached the previous
        // run's key set fetches the new one; the rogue key shares it, as a
        // forger would.
        let kid = format!("judge-{}", random_id(10));
        let idp = Arc::new(Idp {
            setup: setup.clone(),
            key: SigningKey::generate(&kid),
            rogue: SigningKey::generate(&kid),
            state: Mutex::new(State::default()),
        });
        let o = idp.clone();
        let oidc = Server::serve(oidc, Arc::new(move |r| o.oidc(r)))
            .map_err(|e| format!("cannot listen on the OIDC port {}: {e}", setup.oidc_port))?;
        let g = idp.clone();
        let github = Server::serve(github, Arc::new(move |r| g.github(r))).map_err(|e| {
            format!(
                "cannot listen on the GitHub port {}: {e}",
                setup.github_port
            )
        })?;
        Ok(Providers {
            idp,
            _oidc: oidc,
            _github: github,
        })
    }
}

fn oauth_error(status: u16, code: &str) -> Response {
    Response::json(status, &json!({"error": code}))
}

impl Idp {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn add(&self, profile: Profile) -> String {
        let id = random_id(9);
        self.lock().profiles.insert(id.clone(), profile);
        id
    }

    pub fn profile(&self, id: &str) -> Option<Profile> {
        self.lock().profiles.get(id).cloned()
    }

    pub fn set_profile(&self, id: &str, profile: Profile) {
        self.lock().profiles.insert(id.to_owned(), profile);
    }

    /// The provider's notion of now follows the server's test clock.
    pub fn set_offset(&self, offset: i64) {
        self.lock().offset = offset;
    }

    fn now(&self) -> i64 {
        system_now() + self.lock().offset
    }

    /// Authorization requests made for an account, oldest first.
    pub fn grants(&self, profile: &str) -> Vec<(String, Grant)> {
        let st = self.lock();
        st.order
            .iter()
            .filter_map(|c| st.codes.get(c).map(|g| (c.clone(), g.clone())))
            .filter(|(_, g)| g.profile == profile)
            .collect()
    }

    pub fn grant(&self, code: &str) -> Option<Grant> {
        self.lock().codes.get(code).cloned()
    }

    /// A second code for the same authorization request, as if the person had
    /// approved it again: same PKCE challenge, same nonce.
    pub fn mint_like(&self, code: &str) -> Option<String> {
        let mut st = self.lock();
        let mut g = st.codes.get(code)?.clone();
        g.used = false;
        g.redeemed = None;
        let new = random_id(16);
        st.codes.insert(new.clone(), g);
        st.order.push(new.clone());
        Some(new)
    }

    /// Everything the providers handed out that a server must keep to itself:
    /// access tokens and ID tokens.
    pub fn issued(&self) -> Vec<String> {
        self.lock().issued.clone()
    }

    fn authorize(&self, r: &Request, kind: Kind) -> Response {
        let (client, redirect) = match kind {
            Kind::Oidc => (
                self.setup.oidc_client_id.as_str(),
                self.setup.callback(crate::setup::OIDC),
            ),
            Kind::Github => (
                self.setup.github_client_id.as_str(),
                self.setup.callback(crate::setup::GITHUB),
            ),
        };
        let p = |k: &str| r.param(k);
        if p("client_id").as_deref() != Some(client) {
            return Response::text(400, "unknown client_id");
        }
        let redirect_uri = p("redirect_uri").unwrap_or_else(|| redirect.clone());
        if redirect_uri != redirect {
            return Response::text(400, "redirect_uri is not the registered callback");
        }
        if kind == Kind::Oidc && p("response_type").as_deref() != Some("code") {
            return Response::text(400, "response_type must be code");
        }
        let Some(user) = r.cookie("judge_user") else {
            return Response::text(401, "no judge_user cookie: nobody is signed in here");
        };
        let Some(profile) = self.profile(&user) else {
            return Response::text(401, "unknown judge_user");
        };
        let state = p("state");
        let with_state = |mut url: String| {
            if let Some(s) = &state {
                url.push_str(&format!("&state={}", http::encode(s)));
            }
            url
        };
        let sep = if redirect_uri.contains('?') { '&' } else { '?' };
        if profile.deny {
            return Response::redirect(&with_state(format!(
                "{redirect_uri}{sep}error=access_denied"
            )));
        }
        let code = random_id(16);
        let grant = Grant {
            kind,
            profile: user,
            client_id: client.to_owned(),
            redirect_uri: redirect_uri.clone(),
            state: state.clone(),
            nonce: p("nonce"),
            challenge: p("code_challenge"),
            method: p("code_challenge_method"),
            used: false,
            redeemed: None,
        };
        let mut st = self.lock();
        st.codes.insert(code.clone(), grant);
        st.order.push(code.clone());
        Response::redirect(&with_state(format!("{redirect_uri}{sep}code={code}")))
    }

    /// Reads the client credentials and the token-request fields from a form
    /// or JSON body and HTTP Basic.
    fn token_fields(r: &Request) -> HashMap<String, String> {
        let mut fields: HashMap<String, String> =
            if r.header("content-type").is_some_and(|c| c.contains("json")) {
                r.json()
                    .and_then(|v| v.as_object().cloned())
                    .map(|o| {
                        o.into_iter()
                            .filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_owned())))
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                r.form().into_iter().collect()
            };
        if let Some(basic) = r.header("authorization").and_then(|a| {
            a.strip_prefix("Basic ")
                .or_else(|| a.strip_prefix("basic "))
        }) {
            if let Some(decoded) =
                jwt::b64_decode(basic.trim()).and_then(|b| String::from_utf8(b).ok())
            {
                if let Some((id, secret)) = decoded.split_once(':') {
                    fields.insert("client_id".into(), http::decode(id));
                    fields.insert("client_secret".into(), http::decode(secret));
                }
            }
        }
        fields
    }

    /// Redeems a code: client, redirect and PKCE checked as a strict provider
    /// would. Returns the grant or the OAuth error.
    fn redeem(&self, r: &Request, kind: Kind) -> Result<Grant, &'static str> {
        let f = Self::token_fields(r);
        let (id, secret) = match kind {
            Kind::Oidc => (&self.setup.oidc_client_id, &self.setup.oidc_client_secret),
            Kind::Github => (
                &self.setup.github_client_id,
                &self.setup.github_client_secret,
            ),
        };
        if kind == Kind::Oidc
            && f.get("grant_type").map(String::as_str) != Some("authorization_code")
        {
            return Err("unsupported_grant_type");
        }
        if f.get("client_id") != Some(id) || f.get("client_secret") != Some(secret) {
            return Err("invalid_client");
        }
        let code = f.get("code").cloned().unwrap_or_default();
        let mut st = self.lock();
        let Some(g) = st.codes.get_mut(&code) else {
            return Err("invalid_grant");
        };
        let verifier = f.get("code_verifier");
        let mut result = Ok(());
        if g.used || g.kind != kind {
            result = Err("invalid_grant");
        } else if let Some(redirect) = f.get("redirect_uri") {
            if *redirect != g.redirect_uri {
                result = Err("invalid_grant");
            }
        }
        if result.is_ok() {
            if let Some(challenge) = &g.challenge {
                let ok = g.method.as_deref() == Some("S256")
                    && verifier.is_some_and(|v| pkce_challenge(v) == *challenge);
                if !ok {
                    result = Err("invalid_grant");
                }
            }
        }
        g.used = true;
        g.redeemed = Some(Redemption {
            verifier_sent: verifier.is_some(),
            accepted: result.is_ok(),
            error: result.err().map(str::to_owned),
        });
        result.map(|()| g.clone())
    }

    fn access_token(&self, profile: &str) -> String {
        let token = format!("judge_at_{}", random_id(24));
        let mut st = self.lock();
        st.access.insert(token.clone(), profile.to_owned());
        st.issued.push(token.clone());
        token
    }

    fn bearer_profile(&self, r: &Request) -> Option<Profile> {
        let auth = r.header("authorization")?;
        let token = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
            .or_else(|| auth.strip_prefix("token "))?
            .trim();
        let st = self.lock();
        let id = st.access.get(token)?;
        st.profiles.get(id).cloned()
    }

    fn id_token(&self, grant: &Grant, profile: &Profile) -> String {
        let now = self.now();
        let mut c = json!({
            "iss": self.setup.oidc_issuer(),
            "sub": profile.sub,
            "aud": grant.client_id,
            "iat": now,
            "exp": now + 600,
            "name": profile.name,
        });
        if let Some(n) = &grant.nonce {
            c["nonce"] = json!(n);
        }
        if let Some(e) = &profile.email {
            c["email"] = json!(e);
        }
        if let Some(v) = profile.email_verified {
            c["email_verified"] = json!(v);
        }
        match profile.fault {
            TokenFault::None | TokenFault::BadSignature | TokenFault::AlgNone => {}
            TokenFault::WrongNonce => c["nonce"] = json!(random_id(12)),
            TokenFault::NoNonce => {
                c.as_object_mut().map(|o| o.remove("nonce"));
            }
            TokenFault::WrongIssuer => {
                c["iss"] = json!(format!("http://127.0.0.2:{}", self.setup.oidc_port))
            }
            TokenFault::WrongAudience => c["aud"] = json!("someone-else"),
            TokenFault::Expired => {
                c["iat"] = json!(now - 7200);
                c["exp"] = json!(now - 3600);
            }
        }
        let token = match profile.fault {
            TokenFault::BadSignature => self.rogue.sign(&c),
            TokenFault::AlgNone => jwt::unsigned(&c),
            _ => self.key.sign(&c),
        };
        self.lock().issued.push(token.clone());
        token
    }

    fn oidc(&self, r: Request) -> Response {
        let issuer = self.setup.oidc_issuer();
        match (r.method.as_str(), r.path()) {
            ("GET", "/.well-known/openid-configuration") => Response::json(
                200,
                &json!({
                    "issuer": issuer,
                    "authorization_endpoint": format!("{issuer}/authorize"),
                    "token_endpoint": format!("{issuer}/token"),
                    "userinfo_endpoint": format!("{issuer}/userinfo"),
                    "jwks_uri": format!("{issuer}/jwks"),
                    "response_types_supported": ["code"],
                    "subject_types_supported": ["public"],
                    "id_token_signing_alg_values_supported": ["RS256"],
                    "scopes_supported": ["openid", "email", "profile"],
                    "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post"],
                    "grant_types_supported": ["authorization_code"],
                    "code_challenge_methods_supported": ["S256"],
                    "claims_supported": ["sub", "iss", "aud", "exp", "iat", "nonce", "email", "email_verified", "name"],
                }),
            ),
            ("GET", "/jwks") => Response::json(200, &json!({"keys": [self.key.jwk()]})),
            ("GET", "/authorize") => self.authorize(&r, Kind::Oidc),
            ("POST", "/token") => match self.redeem(&r, Kind::Oidc) {
                Ok(g) => {
                    let Some(profile) = self.profile(&g.profile) else {
                        return oauth_error(400, "invalid_grant");
                    };
                    let id_token = self.id_token(&g, &profile);
                    let access = self.access_token(&g.profile);
                    Response::json(
                        200,
                        &json!({
                            "access_token": access,
                            "token_type": "Bearer",
                            "expires_in": 600,
                            "scope": "openid email profile",
                            "id_token": id_token,
                        }),
                    )
                    .with("Cache-Control", "no-store")
                }
                Err(e) => oauth_error(400, e),
            },
            ("GET", "/userinfo") => match self.bearer_profile(&r) {
                Some(p) => {
                    let mut c = json!({"sub": p.sub, "name": p.name});
                    if let Some(e) = &p.email {
                        c["email"] = json!(e);
                    }
                    if let Some(v) = p.email_verified {
                        c["email_verified"] = json!(v);
                    }
                    Response::json(200, &c)
                }
                None => oauth_error(401, "invalid_token"),
            },
            _ => Response::text(404, "not found"),
        }
    }

    fn github(&self, r: Request) -> Response {
        match (r.method.as_str(), r.path()) {
            ("GET", "/login/oauth/authorize") => self.authorize(&r, Kind::Github),
            ("POST", "/login/oauth/access_token") => {
                let wants_json = r.header("accept").is_some_and(|a| a.contains("json"));
                let body = match self.redeem(&r, Kind::Github) {
                    Ok(g) => {
                        let token = self.access_token(&g.profile);
                        vec![
                            ("access_token", token),
                            ("token_type", "bearer".to_owned()),
                            ("scope", "read:user,user:email".to_owned()),
                        ]
                    }
                    Err(e) => vec![("error", e.to_owned())],
                };
                if wants_json {
                    let obj: serde_json::Map<String, Value> = body
                        .into_iter()
                        .map(|(k, v)| (k.to_owned(), json!(v)))
                        .collect();
                    Response::json(200, &Value::Object(obj))
                } else {
                    let pairs: Vec<(&str, &str)> =
                        body.iter().map(|(k, v)| (*k, v.as_str())).collect();
                    Response::new(200)
                        .with("Content-Type", "application/x-www-form-urlencoded")
                        .body(http::form(&pairs).into_bytes())
                }
            }
            ("GET", "/api/user") => match self.bearer_profile(&r) {
                Some(p) => Response::json(
                    200,
                    &json!({
                        "id": p.sub.parse::<u64>().unwrap_or(1),
                        "login": format!("judge{}", p.sub),
                        "name": p.name,
                        "email": p.email,
                        "avatar_url": format!("{}/avatar/{}", self.setup.github_url(), p.sub),
                    }),
                ),
                None => Response::json(401, &json!({"message": "Bad credentials"})),
            },
            ("GET", "/api/user/emails") => match self.bearer_profile(&r) {
                Some(p) => Response::json(
                    200,
                    &Value::Array(
                        p.gh_emails
                            .iter()
                            .map(|e| {
                                json!({"email": e.email, "primary": e.primary, "verified": e.verified, "visibility": if e.primary { Value::from("private") } else { Value::Null }})
                            })
                            .collect(),
                    ),
                ),
                None => Response::json(401, &json!({"message": "Bad credentials"})),
            },
            _ => Response::text(404, "not found"),
        }
    }

    /// The JWKS, for a client in the same process (the stub).
    pub fn jwks_url(&self) -> Url {
        Url::parse(&format!("{}/jwks", self.setup.oidc_issuer())).expect("issuer URL")
    }
}
