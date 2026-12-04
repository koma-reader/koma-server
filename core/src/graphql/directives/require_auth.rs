use std::borrow::Cow;
use std::future::{Future, ready};

use async_graphql::indexmap::IndexMap;
use async_graphql::registry::location_traits::{
    Directive_At_FIELD_DEFINITION, Directive_At_OBJECT,
};
use async_graphql::registry::{
    __DirectiveLocation, MetaDirective, MetaDirectiveInvocation, Registry,
};
use async_graphql::{Context, Error, Guard, Result, TypeDirective};

use crate::graphql::auth::UserType;

#[derive(Clone, Copy, Debug, Default)]
pub struct RequireAuth;

impl RequireAuth {
    #[must_use]
    pub fn apply() -> MetaDirectiveInvocation {
        MetaDirectiveInvocation {
            name: "requireAuth".to_string(),
            args: IndexMap::new(),
        }
    }
}

impl Guard for RequireAuth {
    fn check(&self, context: &Context<'_>) -> impl Future<Output = Result<()>> + Send {
        let result = context
            .data_opt::<UserType>()
            .ok_or_else(|| Error::new("Missing attribute user"))
            .and_then(UserType::require_user)
            .map(|_| ());
        ready(result)
    }
}

impl TypeDirective for RequireAuth {
    fn name(&self) -> Cow<'static, str> {
        Cow::Borrowed("requireAuth")
    }

    fn register(&self, registry: &mut Registry) {
        registry.add_directive(MetaDirective {
            name: "requireAuth".to_string(),
            description: Some("Requires user authentication".to_string()),
            locations: vec![
                __DirectiveLocation::OBJECT,
                __DirectiveLocation::FIELD_DEFINITION,
            ],
            args: IndexMap::new(),
            is_repeatable: false,
            visible: None,
            composable: None,
        });
    }
}

impl Directive_At_OBJECT for RequireAuth {}

impl Directive_At_FIELD_DEFINITION for RequireAuth {}
