# Port rules

Behavior the port must keep exactly, learned from corrections. Every agent prompt rust-anything writes includes these rules. Edit them by hand, or add one with `rust-anything rules --add`.

- Deprecated server.conf keys are not migrated at startup: in the original, SettingsRegistry is still empty when updateUserConfig runs, so the port leaves them as the JVM does.
- server.conf writes must match the original byte for byte: changed values are JSON-rendered (strings quoted, objects 4-space formatted with sorted keys), trailing comments kept; check against JVM fixtures in rust/core/tests/fixtures.
