# Live test suites

These suites drive the `wm-mcp-server` binary over stdio against a **real**
Integration Server / MSR, and check what really happened on the server
directly (getNode, exportNode, lock status, trigger reports...), because many IS
admin services answer HTTP 200 when they fail.

| Suite | Covers |
|---|---|
| `test_audit.py` | service_audit_get/set, put_node property preservation, runtime properties, node_data_file, config_variables_get |
| `test_locks.py` | writes give back the locks they take, node_unlock |
| `test_deps.py` | ns_dep_* (dependents, references, unresolved incl. global/pipeline variables, search, refactor), node_delete on folders |
| `test_java.py` | java_service_create / java_service_get (compile, imports and shared code, javac errors and rollback, broken siblings), put_node creating Java services, locks |
| `test_scheduler.py` | scheduler_task_add / update: interval in seconds, runAsUser default, start-date keys and formats, read-back and first-run check |
| `test_security.py` | service shells, users, groups, ACLs, account locking, JWT / SAML issuers, OAuth clients, remote servers, on servers that allow the administration services over HTTP and on those that restrict them |
| `test_streaming.py` | Kafka connection, event source, streaming trigger create/update/delete, send events (skipped without Kafka settings) |
| `test_pkgdel.py` | package tools on unknown packages, create/enable/disable/reload state, package_delete and lingering folders |

## Sandbox

Everything happens in the throwaway package `WmMcpDevTest` (root folder
`wmmcpdevtest`), a Kafka alias `WmMcpDevTest_devtest` and the topic
`wmmcp.devtest.events`; all of it is deleted at the end. `test_security.py`
adds a user, a group, an ACL, issuers, an OAuth client and a remote server named
`zzmcp*`, deletes them, and changes the account locking settings for a moment
before putting them back. Nothing else is written, global variables are only read, and only the locks the suites take
themselves are released. Do not run them on a server where those names are in
use.

## Running

Settings come from the environment only (see `livecfg.py`):

```sh
export WM_IS_URL=http://localhost:5555 WM_IS_USER=Administrator
export WM_IS_PASSWORD=...                      # never commit it
# optional, for test_streaming.py:
export WM_TEST_KAFKA_TOPICS="docker exec <kafka-container> /opt/kafka/bin/kafka-topics.sh --bootstrap-server localhost:9092"
export WM_TEST_KAFKA_BOOTSTRAP=<broker host:port as the IS sees it>

cargo build --release
./tests_live/run_all.sh            # or: python3 tests_live/test_deps.py [path/to/wm-mcp-server]
```

`run_all.sh` runs the suites in the order they need (test_audit first: test_deps
reuses its nodes; test_pkgdel last: it deletes the sandbox package; javac must be available to the IS) and exits
non-zero when a check fails.
