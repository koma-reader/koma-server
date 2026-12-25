# async-graphql (8.x) replacing graphql-kotlin 11 + graphql-java (ADR-012)

Scope: map the original's GraphQL layer to async-graphql and answer whether async-graphql can reproduce the original's introspection exactly (ADR-003: "GraphQL schema introspection must match exactly").

## Versions and evidence

- Original: graphql-kotlin `11.0.0` (`gradle/libs.versions.toml:15`), graphql-java via graphql-kotlin, Jetty 12 WebSocket.
- async-graphql: **8.x is still pre-release**. crates.io lists `8.0.0-rc.5` (2026-04-21) as newest; latest stable is `7.2.1` (https://crates.io/api/v1/crates/async-graphql). All crate claims below are from the `8.0.0-rc.5` source, linked on docs.rs.
- Live introspection: taken from the installed server on :4567 (`aboutServer.version = v2.4.2373`, Jetty 12.1.12), not the repo HEAD build (v2.4.2512, `record-server.cmd`). It shows how graphql-kotlin and graphql-java behave. Its type list is older than HEAD: for example `requirePermissions` is not in its directive list. **Record the golden introspection from the HEAD jar before you use it as the gate.**

## 1. Custom scalars

| Original | Name / description | Source | async-graphql mapping |
|---|---|---|---|
| `Long` -> `GraphQLLongAsString` | `LongString` / "A 64-bit signed integer as a String" | `server/src/main/kotlin/suwayomi/tachidesk/graphql/server/primitives/LongAsString.kt:15-21`, hook `server/src/main/kotlin/suwayomi/tachidesk/graphql/server/TachideskGraphQLSchema.kt:83-96` | newtype + `#[Scalar(name = "LongString")]` with a doc comment as the description (https://docs.rs/crate/async-graphql-derive/8.0.0-rc.5/source/src/scalar.rs L39-40, L83) |
| `kotlin.time.Duration` | `Duration` / "An ISO-8601 encoded duration string" | `primitives/DurationAsString.kt:16-22` | newtype scalar; needs a Kotlin-compatible ISO-8601 printer/parser (`Duration.toIsoString()`/`parse`) |
| `Cursor` | `Cursor` / "A location in a connection that can be used for resuming pagination." | `primitives/Cursor.kt:19-26` | newtype scalar over `String` |
| `UploadedFile` | `Upload` / "A file part in a multipart request" | `primitives/Upload.kt:12-18` | a hand-written `InputType` named `Upload`. The built-in `async_graphql::Upload` has the wrong description: "A multipart file upload" (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/types/upload.rs L134-144) |

Behavior: `LongString` serializes `toString()` and accepts only String input, with no Int literals (`LongAsString.kt:24-57`). `Cursor` and `Duration` accept only String or StringValue. Kotlin has no JSON scalar, and graphql-java-extended-scalars is declared (`libs.versions.toml:66`) but not used by any `.kt` file (rg shows no matches).

## 2. Upload / multipart

- Parser: `server/src/main/kotlin/suwayomi/tachidesk/graphql/server/JavalinGraphQLRequestParser.kt:29-63` reads the form fields `operations` and `map` for **both** `multipart/form-data` and `application/x-www-form-urlencoded`. It accepts single and batch requests.
- It handles map paths only at the top level: `variables.<name>` or `variables.<name>.<index>`. A file is placed only when the variable value is `null` (`:99-117`, and the "TODO nested objects" comment at `:97`).
- The controller returns 400 "Invalid mime type" when the content type is not JSON or form, and 401 "CSRF mismatch" for form posts under BASIC_AUTH (`server/src/main/kotlin/suwayomi/tachidesk/graphql/controller/GraphQLController.kt:26-46`).
- Live schema: Upload appears only as `InstallExternalExtensionInput.extensionFile`, `RestoreBackupInput.backup` and `ValidateBackupInput.backup`, all `Upload!`.
- async-graphql: `receive_batch_body`/multipart reads `operations` and `map` (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/http/multipart.rs L79-85) and resolves any variable path. It also has `MultipartOptions{max_file_size,max_num_files}` (L17-60). It does **not** read urlencoded forms. Keep the content-type and CSRF checks in the axum handler.

## 3. Cursor pagination types

- The original hand-rolls Relay-like types. `NodeList` and `Edge` are abstract classes, so they become GraphQL **interfaces**. `Node` is an empty Kotlin interface, so it becomes a GraphQL **union** (`server/src/main/kotlin/suwayomi/tachidesk/graphql/server/primitives/NodeList.kt:8-41`). graphql-kotlin turns an interface with no declared members into a union (https://github.com/ExpediaGroup/graphql-kotlin/blob/11.0.0/generator/graphql-kotlin-schema-generator/src/main/kotlin/com/expediagroup/graphql/generator/internal/extensions/kClassExtensions.kt L66-68).
- Live: `NodeList` is an INTERFACE with 10 implementers, `Edge` an INTERFACE (`cursor: Cursor!`, `node: Node!`), and `Node` a UNION of 17 types. `MangaNodeList` has `edges:[MangaEdge!]!`, `nodes:[MangaType!]!`, `pageInfo:PageInfo!` and `totalCount:Int!`, with **null** field descriptions; descriptions are not inherited from the interface. `PageInfo` fields are sorted alphabetically (endCursor, hasNextPage, hasPreviousPage, startCursor).
- List queries take `condition, filter, orderBy, orderByType, order, before, after, first, last, offset`, in parameter order.
- Cursor value format is `"<id>-<value>"` (`primitives/OrderBy.kt:201-224`). The String-key variant splits on the literal `"\\-"` (`:233`, `:293`).
- async-graphql's `connection` module generates `XConnection`/`XEdge` names and its own PageInfo. **Do not use it.** Model these as `#[derive(Interface)]` NodeList/Edge, a `#[derive(Union)]` Node, and plain objects. async-graphql allows covariant field types on implementers (`is_subtype`, https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/registry/mod.rs L83-93).

## 4. Directives

- `@requireAuth` (FIELD_DEFINITION, OBJECT) and `@requirePermissions(permission: [UserPermission])` (`server/src/main/kotlin/suwayomi/tachidesk/graphql/directives/RequireAuth.kt`, `RequirePermissions.kt`). Their wiring wraps the data fetcher. `requireAuth` also **injects the hidden arguments** `userId`, `permissions` and `role`, and rejects client args with those names (`RequireAuthDirectiveWiring.kt:55-89`).
- Directive usages are not visible in introspection, only the definitions are. Live list, **in this order**: include, skip, requireAuth, deprecated, specifiedBy, oneOf, defer, experimental_disableErrorPropagation.
- async-graphql: `#[TypeDirective(location=...)]` declares type-system directives and `#[Directive(location=...)]` declares executable ones (https://docs.rs/crate/async-graphql-derive/8.0.0-rc.5/source/src/args.rs L1037-1063). `__DirectiveLocation` has every location needed (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/model/directive.rs L1-60), so `defer` and `experimental_disableErrorPropagation` can be declared as definitions.
- For auth, use a guard (`#[graphql(guard = ...)]`) or read `ctx.data::<User>()`. That replaces the argument injection.

## 5. Naming, enums, nullability, deprecation, ordering

| Concern | graphql-kotlin/graphql-java (original) | async-graphql |
|---|---|---|
| Field names | Kotlin names verbatim | snake_case -> `to_lower_camel_case` (heck) (https://docs.rs/crate/async-graphql-derive/8.0.0-rc.5/source/src/args.rs L867-892). This breaks acronyms: `about_web_ui` gives `aboutWebUi`. Live names that need an explicit `#[graphql(name=..)]`: resetWebUIUpdateStatus, updateWebUI, loginTrackerOAuth, backupTTL, webUIChannel, webUIFlavor, webUIInterface, webUIUpdateCheckInterval, aboutWebUI, checkForWebUIUpdate, getWebUIUpdateStatus, webUIUpdateStatusChange |
| Input types | class name + `Input` unless it already ends in "Input" (case-insensitive) (https://github.com/ExpediaGroup/graphql-kotlin/blob/11.0.0/generator/graphql-kotlin-schema-generator/src/main/kotlin/com/expediagroup/graphql/generator/internal/extensions/kClassExtensions.kt L89-96). One class used both ways gives `CategoryMetaType` and `CategoryMetaTypeInput` | name = struct name; `input_name` exists for types derived as both (https://docs.rs/crate/async-graphql-derive/8.0.0-rc.5/source/src/args.rs L121, L286) |
| Enum values | Kotlin constant names verbatim, in declaration order (e.g. `ChapterOrderBy: ID,SOURCE_ORDER,...`; one odd value `H2`) | `rename_items` defaults to SCREAMING_SNAKE, in declaration order. Use `#[graphql(name=..)]` wherever heck differs |
| Nullability | Kotlin `T?` is nullable and `T` is `!` | `Option<T>` / `T`. Same model |
| Deprecation | `@GraphQLDeprecated` **and** Kotlin `@Deprecated` (`@Deprecated` is checked first). Reason is `"$message, replace with $expr"` when ReplaceWith is set (https://github.com/ExpediaGroup/graphql-kotlin/blob/11.0.0/generator/graphql-kotlin-schema-generator/src/main/kotlin/com/expediagroup/graphql/generator/internal/extensions/annotationExtensions.kt L33-54). Live: `SourceType.baseUrl = ", replace with homeUrl"` (empty message). Deprecations exist on fields, args and input fields | `#[graphql(deprecation = "...")]` on fields, args, input fields and enum values. Copy the reason strings **byte for byte** from the golden file |
| Defaults | Kotlin default params are **not** exposed. Live: 0 non-introspection `defaultValue`s | do not use `#[graphql(default)]`, because it would publish a `defaultValue` |
| Object field order | properties first, then functions (https://github.com/ExpediaGroup/graphql-kotlin/blob/11.0.0/generator/graphql-kotlin-schema-generator/src/main/kotlin/com/expediagroup/graphql/generator/internal/types/generateObject.kt L60-63). Each group comes from kotlin-reflect `memberProperties`/`memberFunctions` and is **alphabetical**. Live MangaType: `artist..url`, then `age..unreadCount` | IndexMap in declaration order (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/registry/mod.rs L469, L538). You must write fields in the golden order |
| Query/Mutation | the TopLevelObject list order (`TachideskGraphQLSchema.kt:110-158`), alphabetical within each | `MergedObject` concatenates in tuple order (https://docs.rs/crate/async-graphql-derive/8.0.0-rc.5/source/src/merged_object.rs ~L168-176) |
| Arg order | parameter order | parameter order |
| `__schema.types` | sorted by name. Live order is byte order (uppercase < `__`) | sorted with `str::cmp` (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/model/schema.rs L53). **Same** |
| Union/interface members | alphabetical (live Node, Filter) | variant order (IndexSet). Write variants alphabetically |

## 6. Subscriptions (WebSocket)

Original (`server/src/main/kotlin/suwayomi/tachidesk/graphql/server/subscriptions/ApolloSubscriptionProtocolHandler.kt`):
- It implements **only graphql-transport-ws** message types (`SubscriptionOperationMessage.kt:26-47`): connection_init, subscribe, complete, ping and pong.
- Jetty **echoes any requested subprotocol**. Live handshakes returned `Sec-WebSocket-Protocol: graphql-ws` for a graphql-ws request and accepted requests with no header. Legacy clients get an ack, but `start`/`stop` fall to `onUnknownOperation`, which logs and ignores them (`:90`, `:198-202`). **The legacy subscriptions-transport-ws protocol does not work in the original.**
- Auth comes from `connection_init.payload.Authorization` (`:156-168`). A repeated init re-acks and can upgrade a Visitor.
- Subscribe before init runs with an empty context (`ApolloSubscriptionSessionState.kt:45-46`).
- A duplicate id closes the socket with **4409** (`:118-122`).
- A result with errors is sent as `{"type":"error","id",payload: errors}`; otherwise `next` is sent (`:137-141`).
- The server **never sends `complete`**: `getCompleteMessage()` is `emptyFlow()` (`ApolloSubscriptionSessionState.kt:69-74`), both for natural completion and for a client `complete`.
- An unparsable message gets a reply of `{"type":"error"}` with no id, and the socket stays open (`:73`).

async-graphql (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/http/websocket.rs):
- It supports both protocols: `ALL_WEBSOCKET_PROTOCOLS = ["graphql-transport-ws","graphql-ws"]` (L23, L499-533). `subscribe` and `complete` are serde aliases of `start` and `stop` (L552, L561).
- A repeated init closes with 4429 (L360-369).
- Subscribe before init closes with 1011 (L388).
- A parse error closes with 1002 (L337).
- A duplicate id silently replaces the existing stream (`streams.insert`, L380).
- It **sends `complete`** on stream end and on client stop.
- It never sends `error`: errors travel inside `next` (L612 comment).
- Keepalive timeout closes with 3008.
- `async-graphql-axum` `GraphQLProtocol` rejects a missing or unknown `Sec-WebSocket-Protocol` with **400** (https://docs.rs/crate/async-graphql-axum/8.0.0-rc.5/source/src/subscription.rs L40-55).

## Key question: identical introspection/SDL?

**Not with stock async-graphql.** You can match the user-defined part (types, fields, args, descriptions, deprecations, order) by writing explicit names, descriptions and declaration order. The built-in part differs, and no public API overrides it:

1. **Built-in scalar descriptions.** The original has "Built-in Boolean/Int/Float/String". async-graphql uses spec prose, e.g. "The `Boolean` scalar type represents..." (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/types/external/bool.rs L3, integers.rs L3, floats.rs L3, string.rs L8).
2. **Extra `ID` scalar.** The original has no ID. async-graphql always registers ID and treats it as a system type that is always visible (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/registry/mod.rs L1340, L2059-2065).
3. **`__schema.description`.** The original returns `null`. async-graphql returns a hard-coded string (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/model/schema.rs L30-34).
4. **Directive order.** async-graphql sorts by name (schema.rs L113). The original keeps insertion order.
5. **Built-in directive text differs:**
   - include: original "...is true", async-graphql "...is true." (registry/mod.rs L1228).
   - deprecated: original "Marks the field, argument, input field or enum value as deprecated" and arg "The reason for the deprecation"; async-graphql "Marks an element of a GraphQL schema as no longer supported." (L1256-1278).
   - specifiedBy and oneOf texts also differ (L1294-1325).
   - The `deprecated(reason:)` type is `String!` in the original and `String` in async-graphql (L1276).
   - async-graphql does not define `defer` or `experimental_disableErrorPropagation`; declare them yourself.
6. **Introspection meta-types differ.** These appear in `__schema.types`.
   - Original `__Type` fields end with `isOneOf` (with its own description), `specifiedByURL`, and a deprecated `specifiedByUrl`. async-graphql has `specifiedByURL` then `isOneOf`, and no `specifiedByUrl` (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/model/type.rs L233-246).
   - Original `__Schema` field order: description, types, queryType, mutationType, directives, subscriptionType. async-graphql puts subscriptionType before directives.
   - The original's meta-type descriptions are mostly null. async-graphql's are doc comments (model/*.rs).
7. **SDL text.** `Schema::sdl_with_options` (https://docs.rs/crate/async-graphql/8.0.0-rc.5/source/src/registry/export_sdl.rs L10-121) prints differently from graphql-java's SchemaPrinter. Compare introspection JSON, not SDL text.

## Semantic traps

- The heck camelCase conversion breaks acronym names (12 live names, listed in section 5). Enum `H2` and similar need explicit names.
- graphql-kotlin field order (alphabetical properties, then alphabetical functions) is **not** source order. Writing Rust fields in Kotlin source order will fail the gate.
- Kotlin `@Deprecated` (15 uses) also deprecates in GraphQL. Empty messages produce a leading `", replace with X"`.
- Interface field descriptions are **not** inherited by implementers (null on `MangaNodeList`). Do not copy them over.
- Empty Kotlin interfaces become UNIONs (`Node`, `Filter`, `Preference`). Interfaces with members become INTERFACEs (`MetaType`, `NodeList`, `Edge`).
- `LongString` rejects JSON numbers, both as variables and as literals.
- Multipart uploads in nested paths are ignored by the original but honored by async-graphql. The original also accepts urlencoded `operations`.
- WS: there are 8 behavior differences (sections 6/7), most importantly the `error` vs `next` frame for errors, the missing `complete`, 4409 vs silent replace, and connections without a subprotocol header.
- The original returns graphql-java errors with the stack trace appended to the message (`TachideskGraphQLServer.kt:75-80`). ADR-003 does not compare error text, but the error object shape (`extensions`, `locations`) can differ.
- `requireAuth` adds `userId`/`permissions`/`role` to resolver args. Clients sending args with those names get an error.

## Recommendation

1. Use async-graphql with a pinned `=8.0.0-rc.5` or stable 7.2.x, because 8.x is not final. Use the derive (static) API with explicit `name`/`desc`/`deprecation` attributes everywhere. Generate those attributes from the golden introspection JSON (recorded from the HEAD jar) instead of writing them by hand.
2. For the built-in differences (introspection items 1-6), **vendor async-graphql via `[patch.crates-io]`** with a small patch:
   - scalar descriptions
   - no ID registration
   - `__schema.description` returns null
   - unsorted (insertion-order) directives
   - built-in directive texts and `deprecated.reason: String!`
   - `__Type.specifiedByUrl` (deprecated)
   - field order and descriptions of the meta-types

   The alternative is an axum layer that answers introspection-only requests from a stored response. That only works for fixed query texts, so it is weaker.
3. The gate is a mandatory case: full `IntrospectionQuery` JSON from the original vs the port, compared deeply, with array order kept.
4. WebSocket: write a ~200-line axum handler that reproduces the original graphql-transport-ws behavior (section 6) and uses `Schema::execute_stream`. Use async-graphql's `WebSocket` only for the `graphql-ws` subprotocol, which the original never really supported, so ADR-012 is still met. Accept connections with no subprotocol header and echo whatever the client requested.
5. Uploads: write a custom `Upload` InputType for the description. Keep the content-type and CSRF checks in the handler, and decide whether urlencoded `operations` must still be accepted.
