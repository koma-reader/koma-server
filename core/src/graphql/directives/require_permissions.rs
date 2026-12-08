use std::borrow::Cow;
use std::future::{Future, ready};

use async_graphql::indexmap::IndexMap;
use async_graphql::registry::location_traits::{
    Directive_At_FIELD_DEFINITION, Directive_At_OBJECT,
};
use async_graphql::registry::{
    __DirectiveLocation, Deprecation, MetaDirective, MetaDirectiveInvocation, MetaInputValue,
    Registry,
};
use async_graphql::{Context, Error, Guard, InputType, Result, TypeDirective, Value};

use crate::graphql::auth::{UserPermission, UserType};

#[derive(Clone, Copy, Debug)]
pub struct RequirePermissions {
    pub permission: &'static [UserPermission],
}

impl RequirePermissions {
    #[must_use]
    pub const fn new(permission: &'static [UserPermission]) -> Self {
        Self { permission }
    }
}

impl Guard for RequirePermissions {
    fn check(&self, context: &Context<'_>) -> impl Future<Output = Result<()>> + Send {
        let result = context
            .data_opt::<UserType>()
            .ok_or_else(|| Error::new("Missing attribute user"))
            .and_then(|user| user.require_permissions(self.permission));
        ready(result)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RequirePermissionsDirective;

impl RequirePermissionsDirective {
    #[must_use]
    pub fn apply(permission: &[UserPermission]) -> MetaDirectiveInvocation {
        let mut args = IndexMap::new();
        args.insert(
            "permission".to_owned(),
            Value::List(
                permission
                    .iter()
                    .map(<UserPermission as InputType>::to_value)
                    .collect(),
            ),
        );
        MetaDirectiveInvocation {
            name: "requirePermissions".to_owned(),
            args,
        }
    }
}

impl TypeDirective for RequirePermissionsDirective {
    fn name(&self) -> Cow<'static, str> {
        Cow::Borrowed("requirePermissions")
    }

    fn register(&self, registry: &mut Registry) {
        let mut args = IndexMap::new();
        args.insert(
            "permission".to_owned(),
            MetaInputValue {
                name: "permission".to_owned(),
                description: None,
                ty: <Vec<UserPermission> as InputType>::create_type_info(registry),
                deprecation: Deprecation::NoDeprecated,
                default_value: None,
                visible: None,
                inaccessible: false,
                tags: Vec::new(),
                is_secret: false,
                directive_invocations: Vec::new(),
            },
        );
        registry.add_directive(MetaDirective {
            name: "requirePermissions".to_owned(),
            description: Some("Requires the user to have all of the given permissions".to_owned()),
            locations: vec![
                __DirectiveLocation::OBJECT,
                __DirectiveLocation::FIELD_DEFINITION,
            ],
            args,
            is_repeatable: false,
            visible: None,
            composable: None,
        });
    }
}

impl Directive_At_OBJECT for RequirePermissionsDirective {}

impl Directive_At_FIELD_DEFINITION for RequirePermissionsDirective {}
