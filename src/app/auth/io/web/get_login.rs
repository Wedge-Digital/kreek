use crate::app::auth::auth_backend::AuthSession;
use crate::app::auth::context::AuthContext;
use crate::app::auth::io::web::auth_layout::AuthLayout;
use crate::app::auth::routes::Routes;
use askama::Template;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};

#[derive(Template, Default)]
#[template(path = "auth-login.html")]
pub struct LoginTemplate {
    pub username_value: String,
    pub password_value: String,
    pub login_error: Option<String>,
    pub routes: Routes,
}

impl IntoResponse for LoginTemplate {
    fn into_response(self) -> Response {
        match self.render() {
            Ok(html) => Html(html).into_response(),
            Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
}

/// Un coach déjà connecté n'a rien à faire sur le formulaire : il repart vers
/// l'accueil authentifié que l'hôte a injecté dans `AuthContext`.
pub async fn login_form(
    auth_session: AuthSession,
    State(ctx): State<AuthContext>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if auth_session.user.is_some() {
        return redirect_home(&ctx.authenticated_home, &headers);
    }

    if headers.contains_key("hx-request") {
        LoginTemplate::default().into_response()
    } else {
        match LoginTemplate::default().render() {
            Ok(content) => AuthLayout { content }.into_response(),
            Err(e) => {
                tracing::error!("render failed: {e}");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}

fn redirect_home(home: &str, headers: &HeaderMap) -> Response {
    if headers.contains_key("hx-request") {
        if let Ok(valeur) = HeaderValue::from_str(home) {
            let mut reponse = StatusCode::OK.into_response();
            reponse.headers_mut().insert("HX-Redirect", valeur);
            return reponse;
        }
    }
    Redirect::to(home).into_response()
}
