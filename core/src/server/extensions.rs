use crate::user::role::UserType;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedUser(pub UserType);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BasicAuthValid(pub bool);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsrfCheck {
    pub session_token: Option<String>,
    pub cookie_token: Option<String>,
}

impl CsrfCheck {
    #[must_use]
    pub fn matches(&self) -> bool {
        self.session_token.is_some() && self.session_token == self.cookie_token
    }
}
