"""HTTP acceptance check. Run against a disposable management database."""
import http.cookiejar
import json
import os
import secrets
import urllib.error
import urllib.request

origin = os.environ["DBW_ORIGIN"]
suffix = secrets.token_hex(6)
password = secrets.token_hex(16)


def browser():
    return urllib.request.build_opener(
        urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar())
    )


def call(client, path, body=None, expected=200, request_origin=origin, extra_headers=None):
    payload = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(origin + path, payload, {
        "Content-Type": "application/json", "Origin": request_origin, **(extra_headers or {})
    })
    try:
        response = client.open(req, timeout=20)
    except urllib.error.HTTPError as err:
        response = err
    with response:
        assert response.status == expected, (path, response.status, expected)
        if response.headers.get_content_type() == "application/json":
            return json.load(response)


admin, dba = browser(), browser()
call(dba, "/api/connections", expected=401)
call(admin, "/api/login", {"name": "admin", "password": os.environ["DBW_ADMIN_PASSWORD"]})
account = {"name": suffix, "password": password}
call(admin, "/api/admin", {"action": "account", **account}, 403, "https://other.invalid")
call(admin, "/api/admin", {"action": "account", **account}, 204)
call(dba, "/api/login", account)
call(dba, "/api/admin", expected=403)
assert call(dba, "/api/connections") == []
call(admin, "/api/admin", {"action": "connection", "name": suffix, "dsn": password,
                           "environment": "test", "engine": "postgres"}, 204)
overview = call(admin, "/api/admin")
assert password not in json.dumps(overview)
def named_id(rows):
    return next(row["id"] for row in rows if row["name"] == suffix)

grant = {"action": "grant", "account": named_id(overview["accounts"]),
         "connection": named_id(overview["connections"])}
call(admin, "/api/admin", {**grant, "allow": True}, 204)
rows = call(dba, "/api/connections")
assert rows == [{"id": grant["connection"], "engine": "postgres",
                 "name": suffix, "environment": "test"}]
call(admin, "/api/admin", {**grant, "allow": False}, 204)
assert call(dba, "/api/connections") == []
connection_id = grant["connection"]
edit = {"action": "edit_connection", "id": connection_id, "name": suffix+"-edited",
        "environment": "production", "enabled": True}
call(dba, "/api/admin", edit, 403)
call(dba, "/api/admin/probe", {"connection": connection_id}, 403)
call(admin, "/api/admin", {**grant, "allow": True}, 204)
call(admin, "/api/admin", {**edit, "enabled": False}, 204)
assert call(dba, "/api/connections") == []
call(admin, "/api/admin/probe", {"connection": connection_id}, 409)
call(admin, "/api/admin", edit, 204)
assert call(dba, "/api/connections")[0]["name"] == edit["name"]
assert call(admin, "/api/admin/probe", {"connection": connection_id})["outcome"] == "probe.failed"
if probe_dsn := os.environ.get("DBW_TEST_PG_DSN"):
    call(admin, "/api/admin", {**edit, "dsn": probe_dsn}, 204)
    call(admin, "/api/admin", {**edit, "dsn": ""}, 204)
    assert call(admin, "/api/admin/probe", {"connection": connection_id})["outcome"] == "probe.ok"
    assert probe_dsn not in json.dumps(call(admin, "/api/admin"))
target = grant["account"]
status = {"action": "account_status", "account": target}
call(dba, "/api/admin", {**status, "enabled": False}, 403)
call(admin, "/api/admin", {**status, "enabled": False}, 204)
call(dba, "/api/connections", expected=401)
call(dba, "/api/login", account, 401)
call(admin, "/api/admin", {**status, "enabled": True}, 204)
call(dba, "/api/connections", expected=401)
call(dba, "/api/login", account)
new_password = secrets.token_hex(16)
call(admin, "/api/admin", {"action": "reset_password", "account": target,
                           "password": new_password}, 204)
call(dba, "/api/connections", expected=401)
call(dba, "/api/login", account, 401)
call(dba, "/api/login", {**account, "password": new_password})
call(dba, "/api/logout", {})
call(dba, "/api/connections", expected=401)
print("PASS: login, admin isolation, origin validation, grant, revoke, disable, restore, password reset, logout")



call(dba, "/api/admin/audit", expected=401)
call(dba, "/api/login", {**account, "password": new_password})
call(dba, "/api/admin/audit", expected=403)
call(admin, "/api/admin/audit?before=0", expected=400)
for _ in range(25):
    call(admin, "/api/admin", {"action": "session_hours", "hours": 8}, 204)
first_page = call(admin, "/api/admin/audit")
assert len(first_page["events"]) == 25
second_page = call(admin, f"/api/admin/audit?before={first_page['next_before']}")
assert all(event["id"] < first_page["next_before"] for event in second_page["events"])
assert any(event["action"] == "account.reset_password" for event in second_page["events"])
assert password not in json.dumps(second_page)
print("PASS: audit authorization, pagination, and credential exclusion")

call(dba, "/api/admin", {"action": "delete_connection", "id": connection_id}, 403)
call(admin, "/api/admin", {**grant, "allow": True}, 204)
call(admin, "/api/admin", {"action": "delete_connection", "id": connection_id}, 204)
assert call(dba, "/api/connections") == []
assert all(row["id"] != connection_id for row in call(admin, "/api/admin")["connections"])
call(admin, "/api/admin/probe", {"connection": connection_id}, 404)
call(admin, "/api/admin", edit, 404)
call(admin, "/api/admin", {"action": "connection", "name": edit["name"], "dsn": password,
                           "environment": "test", "engine": "postgres"}, 204)
assert call(dba, "/api/connections") == []
assert any(event["action"] == "connection.delete" for event in call(admin, "/api/admin/audit")["events"])
print("PASS: connection deletion, grant removal, name reuse and audit")

assert call(dba, "/api/me")["name"] == account["name"]
change = {"current_password": new_password, "new_password": secrets.token_hex(16)}
call(dba, "/api/me/password", change, 403, "https://other.invalid")
call(dba, "/api/me/password", {**change, "current_password": password}, 403)
call(dba, "/api/me/password", change, 204)
call(dba, "/api/me", expected=401)
call(dba, "/api/login", {**account, "password": new_password}, 401)
call(dba, "/api/login", {**account, "password": change["new_password"]})
assert any(event["action"] == "account.change_password" for event in call(admin, "/api/admin/audit")["events"])
print("PASS: profile, current-password verification, session revocation and audit")

if probe_dsn := os.environ.get("DBW_TEST_PG_DSN"):
    from urllib.parse import unquote, urlsplit

    target = urlsplit(probe_dsn)
    params = {"host": target.hostname, "port": target.port or 5432,
              "database": unquote(target.path[1:]), "username": unquote(target.username or ""),
              "password": unquote(target.password or "")}
    creation = {"action": "connection", "name": suffix + "-structured", "engine": "postgres",
                "environment": "test", "description": "Structured test", "parameters": params}
    call(admin, "/api/admin", {**creation, "parameters": {**params, "port": 0}}, 400)
    call(admin, "/api/admin", creation, 204)
    row = next(item for item in call(admin, "/api/admin")["connections"]
               if item["name"] == creation["name"])
    assert row["description"] == "Structured test"
    assert "parameters" not in row and "dsn" not in row
    fields_url = f"/api/admin/connections/{row['id']}/fields"
    call(dba, fields_url, expected=403)
    assert call(admin, fields_url) == {key: value for key, value in params.items() if key != "password"}
    call(admin, "/api/admin", {"action":"edit_connection","id":row["id"],"name":row["name"],
                              "environment":"test","enabled":True,"description":"Updated structure",
                              "parameters":{**params,"password":""}}, 204)
    assert next(item for item in call(admin,"/api/admin")["connections"] if item["id"] == row["id"])["description"] == "Updated structure"
    assert call(admin, "/api/admin/probe", {"connection": row["id"]})["outcome"] == "probe.ok"
    change_engine = {"action":"edit_connection","id":row["id"],"name":row["name"],
                     "environment":"test","enabled":True,"engine":"redis"}
    call(admin, "/api/admin", change_engine, 400)
    call(admin, "/api/admin", {**change_engine,"parameters":{"host":"127.0.0.1","port":6379,
                              "database":"0","username":"","password":""}}, 204)
    assert call(admin, fields_url)["database"] == "0"
    call(admin, "/api/admin", {**change_engine,"engine":"postgres","parameters":params}, 204)
    print("PASS: structured PostgreSQL creation, description, validation and probe")

row = next(item for item in call(admin, "/api/admin")["connections"] if item["name"] == edit["name"])
call(admin, "/api/admin", {"action": "save_group", "name": suffix, "members": [row["id"]]}, 204)
group_id = next(group["id"] for group in call(admin, "/api/admin")["groups"]
                if group["name"] == suffix)
group_grant = {"action": "group_grant", "group": group_id, "account": grant["account"]}
call(dba, "/api/admin", {**group_grant, "level": "ddl"}, 403)
call(admin, "/api/admin", {**group_grant, "level": "invalid"}, 400)
call(admin, "/api/admin", {**group_grant, "level": "ddl"}, 204)
assert any(item["id"] == row["id"] for item in call(dba, "/api/connections"))
call(admin, "/api/admin", {"action": "save_group", "id": group_id, "name": suffix, "members": []}, 204)
assert call(dba, "/api/connections") == []
call(admin, "/api/admin", {"action": "delete_group", "id": group_id}, 204)
assert all(item[1] != group_id for item in call(admin, "/api/admin")["group_grants"])
print("PASS: group authorization, live membership changes, and deletion")

source_id = row["id"]
source_policy = {"account": grant["account"], "networks": ["198.51.100.0/24"]}
source_route = "/api/admin/sources"
call(dba, source_route, source_policy, 403)
call(admin, source_route, {**source_policy, "networks": ["bad-address"]}, 400)
call(admin, source_route, source_policy, 204)
call(admin, "/api/admin", {"action": "grant", "account": grant["account"],
                           "connection": source_id, "allow": True}, 204)
other = browser()
other_account = {"name": suffix + "-other", "password": password}
call(admin, "/api/admin", {"action": "account", **other_account}, 204)
other_id = next(row["id"] for row in call(admin, "/api/admin")["accounts"]
                if row["name"] == other_account["name"])
call(admin, "/api/admin", {**grant, "account": other_id, "connection": source_id, "allow": True}, 204)
call(other, "/api/login", other_account)
assert any(item["id"] == source_id for item in call(other, "/api/connections"))
assert call(dba, "/api/connections", extra_headers={"X-Dbwong-Client-IP": "198.51.100.1",
                                                     "X-Forwarded-For": "198.51.100.1"}) == []
assert call(admin, source_route, extra_headers={"X-Dbwong-Client-IP": "198.51.100.1"})["ip"] == "127.0.0.1"
call(admin, source_route, {**source_policy, "networks": ["127.0.0.0/8", "2001:db8::/32"]}, 204)
assert any(item["id"] == source_id for item in call(dba, "/api/connections"))
assert any(event["action"] == "account.sources" for event in call(admin, "/api/admin/audit")["events"])
print("PASS: account allowlist, CIDR validation, untrusted spoofed headers and audit")

draft = {"title": "initial", "engine": "postgres", "body": "SELECT 1"}
saved = call(dba, "/api/scripts", draft)
script_id = saved["id"]
assert saved["revision"] == 1
assert len(call(dba, "/api/scripts")["entries"]) == 1
assert call(admin, "/api/scripts")["entries"] == []
revision_url = f"/api/scripts/{script_id}/revisions/1"
assert call(dba, revision_url)["body"] == "SELECT 1"
call(admin, revision_url, expected=404)
call(dba, f"/api/admin/scripts/{script_id}/revisions/1", expected=403)
assert call(admin, f"/api/admin/scripts/{script_id}/revisions/1")["body"] == "SELECT 1"
update = {**draft, "id": script_id, "base_revision": 1, "title": "second", "body": "SELECT 2"}
assert call(dba, "/api/scripts", update)["revision"] == 2
latest_script_url = f"/api/scripts/{script_id}/latest"
assert call(dba, latest_script_url)["body"] == "SELECT 2"
assert call(dba, latest_script_url)["revision"] == 2
call(other, latest_script_url, expected=404)
call(dba, "/api/scripts", update, 409)
assert call(dba, revision_url)["title"] == "initial"
assert any(event["action"] == "script.inspect" for event in call(admin, "/api/admin/audit")["events"])
print("PASS: private scripts, immutable revisions, update conflict and admin inspection audit")
for version in range(3, 27):
    assert call(dba, "/api/scripts", {**update, "base_revision": version - 1})["revision"] == version
for index in range(26):
    call(dba, "/api/scripts", {**draft, "title": f"noise {index}", "engine": "mysql"})
assert not any(row["id"] == script_id for row in call(dba, "/api/scripts")["entries"])
assert [row["id"] for row in call(dba, "/api/scripts?q=SECOND&engine=postgres")["entries"]] == [script_id]
assert call(dba, "/api/scripts?q=%25")["entries"] == []
assert call(dba, "/api/scripts?q=second&engine=mysql")["entries"] == []
filtered_scripts = call(dba, "/api/scripts?q=noise&engine=mysql")
assert len(filtered_scripts["entries"]) == 25 and filtered_scripts["next_before"]
next_scripts = call(dba, "/api/scripts?q=noise&engine=mysql&before=" + filtered_scripts["next_before"])
assert [row["title"] for row in next_scripts["entries"]] == ["noise 0"]
assert next_scripts["next_before"] is None
assert call(other, "/api/scripts?q=second")["entries"] == []
call(dba, "/api/scripts?engine=redis", expected=400)
catalog_url = f"/api/scripts/{script_id}/revisions"
catalog = call(dba, catalog_url)
assert [row["revision"] for row in catalog["entries"]] == list(range(26, 1, -1))
assert catalog["next_before"] == 2
assert all(set(row) == {"revision", "title", "created_at"} for row in catalog["entries"])
assert [row["revision"] for row in call(dba, catalog_url + "?before=2")["entries"]] == [1]
assert call(dba, catalog_url + "?before=1") == {"entries": [], "next_before": None}
call(other, catalog_url, expected=404)
print("PASS: personal script search before pagination, engine filter and private revision cursor")
owner_name = call(dba, "/api/me")["name"]
call(dba, "/api/admin/scripts?q=second", expected=403)
assert [row["id"] for row in call(admin, f"/api/admin/scripts?q={owner_name}&engine=postgres")["entries"]] == [script_id]
assert [row["id"] for row in call(admin, "/api/admin/scripts?q=second")["entries"]] == [script_id]
admin_catalog_url = catalog_url.replace("/api/scripts/", "/api/admin/scripts/")
call(dba, admin_catalog_url, expected=403)
assert call(admin, admin_catalog_url) == catalog
assert call(admin, admin_catalog_url + "?before=2") == call(dba, catalog_url + "?before=2")
assert any(event["action"] == "script.catalog" and event["subject"] == script_id
           for event in call(admin, "/api/admin/audit")["events"])
print("PASS: admin script search by owner and title, catalogue pagination, access and audit")
release = call(dba, "/api/releases", {"script": script_id, "revision": 1})
release_url = "/api/releases/" + release["id"]
assert call(dba, release_url)["body"] == "SELECT 1"
call(other, release_url, expected=404)
assert call(other, "/api/releases")["entries"] == []
call(dba, release_url + "/ai", {}, 403)
assert any(row["id"] == release["id"] for row in call(dba, "/api/releases")["entries"])
call(dba, release_url, {"approved":True,"note":"unauthorized"}, 403)
call(admin, release_url, {"approved":True,"note":"reviewed"}, 204)
assert next(row for row in call(dba, "/api/releases")["entries"] if row["id"] == release["id"])["status"] == "approved"
assert all(event["actor"] == call(dba, "/api/me")["name"] for event in call(dba, "/api/audit")["events"])
print("PASS: release submission, immutable review body, admin-only decisions and personal audit")


if probe_dsn:
    target_row = next(item for item in call(admin, "/api/admin")["connections"]
                      if item["name"] == creation["name"])
    query_id = target_row["id"]
    endpoint = "/api/connections/query"
    query_grant = {"action": "grant", "account": grant["account"], "connection": query_id}
    def sql(statement, expected=200, **kwargs):
        return call(dba, endpoint, {"connection": query_id, "sql": statement}, expected, **kwargs)

    sql("SELECT 1", 403)
    call(admin, "/api/admin", {**query_grant, "allow": True, "level": "read"}, 204)
    result = sql("SELECT n AS number FROM generate_series(1, 110) AS n")
    assert result["columns"] == ["number"] and result["rows"][0] == ["1"]
    assert len(result["rows"]) == 100 and result["truncated"]
    sql("SELECT 1; SELECT 2", 422)
    sql("DELETE FROM accounts", 400)
    sql("WITH changed AS (DELETE FROM accounts RETURNING id) SELECT id FROM changed", 422)
    call(admin, source_route, {"account": grant["account"], "networks": ["198.51.100.0/24"]}, 204)
    sql("SELECT 1", 403, extra_headers={"X-Dbwong-Client-IP": "198.51.100.1"})
    call(admin, source_route, {"account": grant["account"], "networks": []}, 204)
    call(admin, "/api/admin", {**query_grant, "allow": False}, 204)
    sql("SELECT 1", 403)
    assert any(event["action"] == "query.ok" and event["subject"] == result["request"]
               for event in call(admin, "/api/admin/audit")["events"])
    print("PASS: real PostgreSQL read, row bound, write rejection, source policy and audit")

if probe_dsn:
    call(admin, "/api/admin", {**query_grant, "allow": True, "level": "read"}, 204)
    tool_endpoint = "/api/agent/tool-calls"
    tool_admin = "/api/admin/tools"
    dispatch = {"tool": "read_query", "connection": query_id, "sql": "SELECT 1 AS n"}
    tool_grant = {"tool": "read_query", "account": grant["account"], "connection": query_id}
    call(dba, tool_endpoint, dispatch, 403)
    call(dba, tool_admin, {**tool_grant, "allow": True}, 403)
    call(admin, tool_admin, {**tool_grant, "allow": True}, 204)
    assert call(dba, tool_endpoint, dispatch)["rows"] == [["1"]]
    call(dba, tool_endpoint, {"tool": "list_objects", "connection": query_id}, 403)
    assert any(item["id"] == query_id for item in call(dba, tool_endpoint, {"tool": "list_connections"}))
    call(admin, "/api/admin", {**query_grant, "allow": False}, 204)
    call(dba, tool_endpoint, dispatch, 403)
    call(admin, "/api/admin", {**query_grant, "allow": True}, 204)
    call(admin, tool_admin, {**tool_grant, "allow": False}, 204)
    call(dba, tool_endpoint, dispatch, 403)
    assert any(event["action"] == "tool.denied" for event in call(admin, "/api/admin/audit")["events"])
    print("PASS: internal tools require both connection and tool grants")

if probe_dsn:
    describe = {"tool": "describe_object", "connection": query_id, "schema": "public", "table": "accounts"}
    call(dba, tool_endpoint, describe, 403)
    call(admin, tool_admin, {**tool_grant, "tool": "describe_object", "allow": True}, 204)
    assert any(row[0] == "id" for row in call(dba, tool_endpoint, describe)["rows"])

# An open application port alone must not be reported as a database handshake.
for engine in ("mysql", "mssql", "mongo", "redis"):
    from urllib.parse import urlsplit
    http_target = urlsplit(origin)
    params = {"host": http_target.hostname, "port": http_target.port,
              "database": "0" if engine == "redis" else "demo",
              "username": "demo", "password": "invalid"}
    payload = {"action": "connection", "name": f"{suffix}-{engine}-probe", "engine": engine,
               "environment": "test", "parameters": params}
    call(admin, "/api/admin", payload, 204)
    probe_id = next(item["id"] for item in call(admin, "/api/admin")["connections"]
                    if item["name"] == payload["name"])
    result = call(admin, "/api/admin/probe", {"connection": probe_id})
    assert result["outcome"] in ("probe.failed", "probe.timeout"), result
print("PASS: four additional probes reject non-database endpoints")

if os.environ.get("DBW_TEST_AUDIT_FAULTS") == "1":
    import socket
    import psycopg2

    assert probe_dsn, "DBW_TEST_PG_DSN must point to the disposable management database"
    with psycopg2.connect(probe_dsn) as management, socket.socket() as listener:
        with management.cursor() as cur:
            cur.execute("""
                SELECT c.relname, obj_description(c.oid),
                       array_agg(a.attname ORDER BY a.attnum),
                       bool_and(col_description(c.oid,a.attnum) IS NOT NULL)
                FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
                JOIN pg_attribute a ON a.attrelid=c.oid AND a.attnum>0 AND NOT a.attisdropped
                WHERE n.nspname='public' AND c.relkind='r' GROUP BY c.oid,c.relname
            """)
            tables = cur.fetchall()
            assert len(tables) == 14
            for table, comment, columns, all_commented in tables:
                assert comment and all_commented, table
                assert {"id","createduser","createdat","updateduser","updatedat","deleted"} <= set(columns)
                cur.execute("""SELECT seqstart,seqincrement,seqmax,seqcache
                              FROM pg_sequence WHERE seqrelid=to_regclass(%s)""",
                            (f"seq_{table}_id",))
                assert cur.fetchone() == (1, 1, 9999999999, 10), table
            cur.execute("""SELECT count(*) FROM pg_constraint WHERE connamespace='public'::regnamespace
                           AND contype='f'""")
            assert cur.fetchone()[0] == 0
            cur.execute("SELECT deleted,updatedat FROM connections WHERE id=%s", (connection_id,))
            deleted, updated = cur.fetchone()
            assert deleted and updated
        print("PASS: V0002 schema, comments, sequences, soft deletion and update triggers")
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        listener.settimeout(0.25)
        fault_target = {**creation, "name": suffix + "-audit-fault",
                        "parameters": {**params, "host": "127.0.0.1", "port": listener.getsockname()[1]}}
        call(admin, "/api/admin", fault_target, 204)
        fault_id = next(item["id"] for item in call(admin, "/api/admin")["connections"]
                        if item["name"] == fault_target["name"])
        call(admin, "/api/admin", {"action": "grant", "account": grant["account"],
                                   "connection": fault_id, "allow": True}, 204)
        call(admin, tool_admin, {**tool_grant, "connection": fault_id, "allow": True}, 204)
        with management.cursor() as cur:
            cur.execute("""
                CREATE FUNCTION reject_test_audit() RETURNS trigger LANGUAGE plpgsql AS $$
                BEGIN
                  IF NEW.action IN ('probe.start','query.start','tool.start','probe.ok') THEN
                    RAISE EXCEPTION 'test audit failure';
                  END IF;
                  RETURN NEW;
                END $$;
                CREATE TRIGGER reject_test_audit BEFORE INSERT ON admin_events
                  FOR EACH ROW EXECUTE FUNCTION reject_test_audit();
            """)
        management.commit()
        try:
            call(admin, "/api/admin/probe", {"connection": fault_id}, 500)
            call(dba, endpoint, {"connection": fault_id, "sql": "SELECT 1"}, 500)
            call(dba, tool_endpoint, {**dispatch, "connection": fault_id}, 500)
            try:
                target_socket, _ = listener.accept()
            except TimeoutError:
                pass
            else:
                target_socket.close()
                raise AssertionError("a target connection was attempted after audit start failed")
            with management.cursor() as cur:
                cur.execute("""
                    CREATE OR REPLACE FUNCTION reject_test_audit() RETURNS trigger LANGUAGE plpgsql AS $$
                    BEGIN
                      IF NEW.action = 'probe.ok' THEN RAISE EXCEPTION 'test audit finish failure'; END IF;
                      RETURN NEW;
                    END $$;
                """)
            management.commit()
            call(admin, "/api/admin/probe", {"connection": query_id}, 500)
            with management.cursor() as cur:
                cur.execute("""UPDATE admin_events SET createdat=now()-interval '31 seconds'
                               WHERE id=(SELECT max(id) FROM admin_events WHERE action='probe.start' AND connection_id=%s)
                               RETURNING id""", (query_id,))
                missing_result = cur.fetchone()[0]
            management.commit()
            review = call(admin, "/api/admin/audit?status=needs_review")["events"]
            assert any(event["id"] == missing_result and event["request"] == missing_result
                       and event["status"] == "needs_review" for event in review)
        finally:
            with management.cursor() as cur:
                cur.execute("DROP TRIGGER reject_test_audit ON admin_events; DROP FUNCTION reject_test_audit()")
            management.commit()
    print("PASS: audit start failure blocks target sockets; result failure stays reviewable")

if probe_dsn:
    cap = "/api/connections/capabilities"
    meta = "/api/connections/metadata"
    call(admin, "/api/admin", {**query_grant, "allow": True, "level": "read"}, 204)
    assert call(dba, cap, {"connection": query_id})["grant"] == "read"
    obj = "M2 Test " + suffix
    ident = '"' + obj + '"'
    def workbench(statement, mode="read", expected=200, target=query_id):
        return call(dba, endpoint, {"connection": target, "sql": statement, "mode": mode}, expected)

    workbench(f"CREATE TABLE {ident} (id int PRIMARY KEY, label text)", "ddl", 403)
    call(admin, "/api/admin", {**query_grant, "allow": True, "level": "write"}, 204)
    assert call(dba, cap, {"connection": query_id})["write"]
    workbench(f"CREATE TABLE {ident} (id int PRIMARY KEY, label text)", "write", 403)
    call(admin, "/api/admin", {**query_grant, "allow": True, "level": "ddl"}, 204)
    assert call(dba, cap, {"connection": query_id})["ddl"]
    workbench(f"CREATE TABLE {ident} (id int PRIMARY KEY, label text)", "ddl")
    found = call(dba, meta, {"kind": "search", "connection": query_id, "term": "M2 Test"})["rows"]
    assert found and found[0][0] == "public" and "M2 Test" in found[0][1], found
    call(dba, meta, {"kind": "search", "connection": query_id, "term": ""}, 400)
    call(dba, meta, {"kind": "search", "connection": query_id, "term": "x" * 201}, 400)
    assert workbench(f"INSERT INTO {ident} VALUES (1, '中文')", "write")["affected"] == 1
    assert workbench(f"UPDATE {ident} SET label='改' WHERE id=1", "write")["affected"] == 1
    assert workbench(f"SELECT label FROM {ident}")["rows"] == [["改"]]
    assert ["public"] in call(dba, meta, {"kind":"namespaces","connection":query_id})["rows"]
    assert any(item[0] == obj for item in call(dba, meta,
        {"kind":"objects","connection":query_id,"schema":"public"})["rows"])
    fields = call(dba, meta, {"kind":"columns","connection":query_id,"schema":"public","object":obj})
    assert fields["rows"][0] == ["id", "integer", "NO", "true"], fields
    assert call(dba, meta, {"kind":"indexes","connection":query_id,"schema":"public","object":obj})["rows"]
    assert workbench(f"DELETE FROM {ident} WHERE id=1", "write")["affected"] == 1
    workbench(f"DROP TABLE {ident}", "ddl")
    workbench("SET ROLE postgres", "ddl", 400)
    call(admin, "/api/admin", {**creation, "name":suffix+"-prod-policy", "environment":"production"}, 204)
    prod_id = next(item["id"] for item in call(admin, "/api/admin")["connections"]
                   if item["name"] == suffix+"-prod-policy")
    call(admin, "/api/admin", {**query_grant,"connection":prod_id,"allow":True,"level":"ddl"}, 204)
    assert not call(dba, cap, {"connection":prod_id})["ddl"]
    workbench(f"CREATE TABLE {ident} (id int)", "ddl", 403, prod_id)
    assert call(admin, "/api/connections/history")["entries"] == []
    history = call(dba, "/api/connections/history")["entries"]
    assert any(item["sql"] == f"DROP TABLE {ident}" and item["status"] == "ok" for item in history)
    assert any(item.get("row_count") is not None and item.get("elapsed_ms") is not None for item in history), history[:3]
    assert any(event["summary"] for event in call(admin, "/api/audit")["events"]), "query events should carry a summary"
    assert any(event["sql"] == f"DROP TABLE {ident}" for event in call(admin, "/api/audit")["events"])
    assert all(event["sql"] is None for event in call(other, "/api/audit")["events"])
    assert any(item["status"] == "denied" and item["connection"] == prod_id for item in history)

    # R09：已批准版本可执行一次到生产，全部成功才标记 released。
    executed = call(admin, f"/api/admin/releases/{release['id']}/execute", {"connection": prod_id})
    assert executed["status"] == "ok", executed
    assert next(row for row in call(dba, "/api/releases")["entries"]
                if row["id"] == release["id"])["status"] == "released"
    call(admin, f"/api/admin/releases/{release['id']}/execute", {"connection": prod_id}, 409)
    assert any(event["action"] == "release.execute.ok" and event["subject"] == release["id"]
               for event in call(admin, "/api/audit")["events"]), "execute audit missing"
    call(admin, "/api/admin", {**query_grant,"allow":False}, 204)
    call(dba, meta, {"kind":"namespaces","connection":query_id}, 403)
    print("PASS M2: capabilities, PostgreSQL metadata, test DML/DDL, production guard and private query history")

if probe_dsn:
    from concurrent.futures import ThreadPoolExecutor
    import time

    call(admin, "/api/admin", {**query_grant, "allow": True, "level": "ddl"}, 204)
    plan = call(dba, endpoint, {"connection":query_id,"sql":"SELECT generate_series(1,10)","explain":True})
    assert plan["columns"] == ["QUERY PLAN"] and plan["rows"]
    call(dba, endpoint, {"connection":query_id,"sql":"SELECT 1; SELECT 2","explain":True}, 422)
    assert call(dba, cap, {"connection":query_id})["cancel"]
    run = secrets.token_hex(16)
    slow = {"connection":query_id,"sql":"SELECT pg_sleep(3)","run_id":run}
    wrong_actor = {"run_id":run}
    with ThreadPoolExecutor() as workers:
        query_future = workers.submit(call, dba, endpoint, slow, 410)
        time.sleep(0.6)
        call(admin, "/api/connections/cancel", wrong_actor, 404)
        call(dba, "/api/connections/cancel", wrong_actor, 202)
        query_future.result(timeout=7)
    assert any(item["status"]=="cancelled" for item in call(dba,"/api/connections/history")["entries"])
    assert any(item["action"]=="query.cancelled" for item in call(admin,"/api/admin/audit")["events"])

    table = "M2 Data " + suffix
    table_id = '"' + table + '"'
    workbench(f"CREATE TABLE {table_id} (part int, id bigint, label text, PRIMARY KEY (part,id))", "ddl")
    base = {"connection":query_id,"schema":"public","table":table}
    def table_call(kind, expected=200, **fields):
        return call(dba,"/api/connections/table",{**base,"kind":kind,**fields},expected)
    values = '{"part":3,"id":9007199254740993,"label":"初值"}'
    preview = table_call("edit",action="insert",values=values)["data"]
    assert preview["sql"].startswith("INSERT INTO") and "$1" in preview["sql"]
    assert table_call("browse")["data"]["items"] == []
    assert table_call("edit",action="insert",values=values,apply=True)["data"]["affected"] == 1
    page=table_call("browse",sort="id",filter_column="label",filter="初")["data"]
    assert page["editable"] and "9007199254740993" in page["items"][0]
    old=page["items"][0]
    table_call("edit",action="update",values='{"label":"更新"}',original=old,apply=True)
    table_call("edit",409,action="delete",original=old,apply=True)
    current=table_call("browse")["data"]["items"][0]
    table_call("edit",action="delete",original=current,apply=True)
    assert table_call("browse")["data"]["items"] == []
    # 单元格级批量编辑：一次事务内更新多行，任一失败整体回滚。
    table_call("edit", action="insert", values='{"part":1,"id":1,"label":"a"}', apply=True)
    table_call("edit", action="insert", values='{"part":1,"id":2,"label":"b"}', apply=True)
    patch_rows = table_call("browse", sort="id")["data"]["items"]
    assert len(patch_rows) == 2
    patched = table_call("patch", changes=[
        {"original": patch_rows[0], "column": "label", "value": "x"},
        {"original": patch_rows[1], "column": "label", "value": "y"},
    ])
    assert patched["data"]["changed"] == 2
    edited_items = table_call("browse", sort="id")["data"]["items"]
    assert [json.loads(item)["label"] for item in edited_items] == ["x", "y"], edited_items
    table_call("patch", 400, changes=[{"original": patch_rows[0], "column": "absent", "value": "z"}])
    small = table_call("browse", offset=0, limit=25)["data"]
    assert small["page_limit"] == 25
    table_call("browse", 400, offset=0, limit=201)
    table_call("browse", 400, offset=0, limit=0)
    workbench(f"DROP TABLE {table_id}", "ddl")
    print("PASS M2: estimated plan, real PostgreSQL cancellation, parameterized row CRUD and conflict detection")

if probe_dsn:
    temp = "m2_temp_" + suffix
    script = f"CREATE TEMP TABLE {temp} (label text); INSERT INTO {temp} VALUES ('a;b'); SELECT label FROM {temp};"
    call(dba, endpoint, {"connection":query_id,"sql":script,"script":True}, 403)
    result=call(dba,endpoint,{"connection":query_id,"sql":script,"mode":"ddl","script":True})
    assert result["failed_at"] is None and result["results"][2]["rows"] == [["a;b"]], result
    atomic = "m2_atomic_" + suffix
    result=call(dba,endpoint, {"connection":query_id,"sql":f"\n-- test line tracking\nCREATE TABLE {atomic}(id int);\n\nSELECT * FROM absent_{suffix};",
                              "mode":"ddl","script":True})
    assert result["failed_at"] == 2 and result["failed_line"] == 5 and result["rolled_back"]
    assert result["results"][0]["line"] == 3
    scoped = call(dba, endpoint, {"connection": query_id, "schema": "public", "sql": "SELECT current_schema"})
    assert scoped["rows"] == [["public"]], scoped
    workbench(f"SELECT * FROM {atomic}", expected=422)
    print("PASS M2: PostgreSQL script boundaries, shared temporary table and atomic rollback")

if probe_dsn:
    tx_table="m2_tx_"+suffix
    workbench(f"CREATE TABLE {tx_table}(id int PRIMARY KEY)", "ddl")
    transaction_url="/api/connections/transaction"
    tx_id=secrets.token_hex(16)
    tx_args={"connection":query_id,"tab":tx_id}
    def transaction(command, expected=200, **extra):
        return call(dba,transaction_url,{**tx_args,"command":command,**extra},expected)
    assert transaction("begin",mode="write")["active"]
    call(dba,transaction_url,{**tx_args,"tab":secrets.token_hex(16),"command":"commit"},409)
    transaction("execute",sql=f"INSERT INTO {tx_table} VALUES(1)")
    assert workbench(f"SELECT id FROM {tx_table}")["rows"] == []
    assert not transaction("rollback")["active"]
    assert workbench(f"SELECT id FROM {tx_table}")["rows"] == []
    transaction("begin",mode="write")
    transaction("execute",sql=f"INSERT INTO {tx_table} VALUES(2)")
    assert not transaction("commit")["active"]
    assert workbench(f"SELECT id FROM {tx_table}")["rows"] == [["2"]]
    precise=workbench("SELECT 9007199254740993::bigint, -12345678901234567890.1234::numeric, DATE '2026-11-29', decode('01ff','hex'), NULL::numeric")
    assert precise["rows"] == [["9007199254740993","-12345678901234567890.1234","2026-11-29","0x01ff",None]],precise
    workbench(f"DROP TABLE {tx_table}", "ddl")
    print("PASS M2: PostgreSQL explicit transaction commit, rollback, tab isolation and exact types")

if redis_dsn := os.environ.get("DBW_TEST_REDIS_DSN"):
    redis_conn={"action":"connection","name":suffix+"-redis-live","engine":"redis","environment":"test","dsn":redis_dsn}
    call(admin,"/api/admin",redis_conn,204)
    redis_id=next(item["id"] for item in call(admin,"/api/admin")["connections"] if item["name"]==redis_conn["name"])
    browse="/api/connections/browse"
    call(dba,browse,{"connection":redis_id,"kind":"keys"},403)
    call(admin,"/api/admin",{"action":"grant","account":grant["account"],"connection":redis_id,"allow":True},204)
    assert call(admin,"/api/admin/probe",{"connection":redis_id})["outcome"]=="probe.ok"
    assert call(dba,cap,{"connection":redis_id})["browser"]
    cursor = "0"
    keys = set()
    scan_pages = 0
    for _ in range(100):
        batch = call(dba, browse, {"connection": redis_id, "kind": "keys",
                                  "pattern": "m2:*", "cursor": cursor})["data"]
        keys.update(batch["items"])
        cursor = batch["next_cursor"]
        scan_pages += 1
        assert isinstance(cursor, str)
        if cursor == "0":
            break
    assert cursor == "0" and "m2:string" in keys, (cursor, keys)
    if os.environ.get("DBW_TEST_REDIS_REQUIRE_PAGING") == "1":
        assert scan_pages > 1 and {f"m2:page:{i}" for i in range(200)} <= keys
    for key,kind in (("m2:string","string"),("m2:list","list"),("m2:set","set"),("m2:hash","hash"),("m2:zset","zset")):
        result=call(dba,browse,{"connection":redis_id,"kind":"key","key":key,"cursor":"0"})["data"]
        assert result["type"]==kind and result["items"],result
    expired=call(dba,browse,{"connection":redis_id,"kind":"key","key":"m2:absent"})["data"]
    assert expired["ttl"]==-2 and expired["items"]==[]
    call(dba,endpoint,{"connection":redis_id,"sql":"SELECT 1"},422)
    print("PASS M2: live Redis probe, scan, all five key types, TTL and grant enforcement")

if mysql_dsn := os.environ.get("DBW_TEST_MYSQL_DSN"):
    mysql_conn={"action":"connection","name":suffix+"-mysql-live","engine":"mysql","environment":"test","dsn":mysql_dsn}
    call(admin,"/api/admin",mysql_conn,204)
    mysql_id=next(item["id"] for item in call(admin,"/api/admin")["connections"] if item["name"]==mysql_conn["name"])
    call(admin,"/api/admin",{"action":"grant","account":grant["account"],"connection":mysql_id,"allow":True,"level":"ddl"},204)
    assert call(admin,"/api/admin/probe",{"connection":mysql_id})["outcome"]=="probe.ok"
    assert call(dba,cap,{"connection":mysql_id})["query"]
    assert call(dba,cap,{"connection":mysql_id})["cancel"]
    run = secrets.token_hex(16)
    with ThreadPoolExecutor() as workers:
        query_future = workers.submit(call, dba, endpoint,
                                     {"connection":mysql_id,"sql":"SELECT COUNT(*) FROM information_schema.schemata WHERE SLEEP(4)=0","run_id":run}, 410)
        time.sleep(0.6)
        call(dba, "/api/connections/cancel", {"run_id":run}, 202)
        query_future.result(timeout=7)
    table="m2_"+suffix
    workbench(f"CREATE TABLE {table}(id BIGINT PRIMARY KEY,label varchar(40))","ddl",target=mysql_id)
    workbench(f"INSERT INTO {table} VALUES(9007199254740993,'test')","write",target=mysql_id)
    result=workbench(f"SELECT id,label FROM {table}",target=mysql_id)
    assert result["rows"]==[["9007199254740993","test"]],result
    assert any(item[0]==table for item in call(dba,meta,{"kind":"objects","connection":mysql_id,"schema":"dbw_test"})["rows"])
    assert call(dba,meta,{"kind":"columns","connection":mysql_id,"schema":"dbw_test","object":table})["rows"][0][3]=="true"
    assert call(dba,endpoint,{"connection":mysql_id,"sql":f"SELECT * FROM {table}","explain":True})["columns"]
    batch=call(dba,endpoint,{"connection":mysql_id,"sql":f"SELECT id FROM {table}; SELECT label FROM {table};","script":True})
    assert len(batch["results"])==2 and batch["failed_at"] is None,batch
    mysql_tab=secrets.token_hex(12)
    mysql_tx={"connection":mysql_id,"tab":mysql_tab}
    call(dba,transaction_url,{**mysql_tx,"command":"begin","mode":"ddl"})
    call(dba,transaction_url,{**mysql_tx,"command":"execute","sql":f"ALTER TABLE {table} ADD COLUMN unused int"},400)
    call(dba,transaction_url,{**mysql_tx,"command":"execute","sql":f"INSERT INTO {table} VALUES(2,'rollback')"})
    call(dba,transaction_url,{**mysql_tx,"command":"rollback"})
    assert workbench(f"SELECT id FROM {table} WHERE id=2",target=mysql_id)["rows"]==[]
    table_endpoint="/api/connections/table"
    table_args={"connection":mysql_id,"schema":"dbw_test","table":table}
    page=call(dba,table_endpoint,{**table_args,"kind":"browse","sort":"id"})["data"]
    assert page["editable"] and json.loads(page["items"][0])["id"]=="9007199254740993",page
    original=page["items"][0]
    edit={**table_args,"kind":"edit","action":"update","values":'{"label":"updated"}',"original":original}
    assert "?" in call(dba,table_endpoint,edit)["data"]["sql"]
    assert call(dba,table_endpoint,{**edit,"apply":True})["data"]["affected"]==1
    call(dba,table_endpoint,{**edit,"apply":True},409)
    current=call(dba,table_endpoint,{**table_args,"kind":"browse"})["data"]["items"][0]
    call(dba,table_endpoint,{**table_args,"kind":"edit","action":"delete","original":current,"apply":True})
    call(dba,table_endpoint,{**table_args,"kind":"edit","action":"insert","values":'{"id":"3","label":"new"}',"apply":True})
    assert workbench(f"SELECT label FROM {table}",target=mysql_id)["rows"]==[["new"]]
    workbench(f"DROP TABLE {table}","ddl",target=mysql_id)
    version = workbench("SELECT VERSION()", target=mysql_id)["rows"][0][0]
    print(f"PASS M2: {version} using MySQL adapter, cancel, metadata, SQL, script, plan, transaction and row CRUD")

if mssql_dsn := os.environ.get("DBW_TEST_MSSQL_DSN"):
    fixture = {"action": "connection", "name": suffix + "-mssql-live",
               "engine": "mssql", "environment": "test", "dsn": mssql_dsn}
    call(admin, "/api/admin", fixture, 204)
    target = next(row["id"] for row in call(admin, "/api/admin")["connections"]
                  if row["name"] == fixture["name"])
    call(dba, endpoint, {"connection": target, "sql": "SELECT 1"}, 403)
    call(admin, "/api/admin", {"action": "grant", "account": grant["account"],
                              "connection": target, "allow": True, "level": "ddl"}, 204)
    assert call(admin, "/api/admin/probe", {"connection": target})["outcome"] == "probe.ok"
    result = workbench("SELECT CAST('2026-11-29' AS date) AS d, "
                       "CAST(9007199254740993 AS bigint) AS i, CAST(NULL AS datetime2) AS n",
                       target=target)
    assert result["rows"] == [["2026-11-29", "9007199254740993", None]], result
    table = "dbo.m2_" + suffix
    workbench(f"CREATE TABLE {table} (id bigint PRIMARY KEY, label nvarchar(40))", "ddl", target=target)
    try:
        workbench(f"INSERT INTO {table} VALUES (1, 'test')", "write", target=target)
        objects = call(dba, meta, {"kind": "objects", "connection": target, "schema": "dbo"})["rows"]
        assert any(row[0] == table.split(".", 1)[1] for row in objects), objects
        response = call(dba, endpoint, {"connection": target, "script": True,
                                       "sql": f"SELECT id FROM {table}\nGO\nSELECT label FROM {table}"})
        assert len(response["results"]) == 2 and response["failed_at"] is None, response
        transaction = {"connection": target, "tab": secrets.token_hex(12)}
        call(dba, transaction_url, {**transaction, "command": "begin", "mode": "write"})
        call(dba, transaction_url, {**transaction, "command": "execute",
                                    "sql": f"INSERT INTO {table} VALUES (2, 'rollback')"})
        call(dba, transaction_url, {**transaction, "command": "rollback"})
        assert workbench(f"SELECT id FROM {table} WHERE id = 2", target=target)["rows"] == []
        path = "/api/connections/table"
        params = {"connection": target, "schema": "dbo", "table": table.split(".", 1)[1]}
        data = call(dba, path, {**params, "kind": "browse"})["data"]
        assert data["editable"] and len(data["items"]) == 1, data
        change = {**params, "kind": "edit", "action": "update", "original": data["items"][0],
                  "values": '{"label":"updated"}'}
        assert call(dba, path, change)["data"]["sql"]
        assert call(dba, path, {**change, "apply": True})["data"]["affected"] == 1
        call(dba, path, {**change, "apply": True}, 409)
        assert workbench(f"SELECT label FROM {table}", target=target)["rows"] == [["updated"]]
    finally:
        workbench(f"DROP TABLE {table}", "ddl", target=target)
    print("PASS M2: live SQL Server probe, metadata, typed rows, GO, test DDL, rollback and optimistic updates")

if mongo_dsn := os.environ.get("DBW_TEST_MONGO_DSN"):
    import pymongo
    from bson import ObjectId
    from bson.int64 import Int64

    with pymongo.MongoClient(mongo_dsn, serverSelectionTimeoutMS=3000) as fixture:
        database = fixture.get_default_database()
        collection_name = "m2_" + suffix
        collections = database[collection_name]
        collections.insert_many([{"order": i, "nested":{"wide":Int64(9007199254740993)}, "internal": ObjectId()}
                                 for i in range(55)])
        collections.create_index("order")
    mongo_conn={"action":"connection","name":suffix+"-mongo-live","engine":"mongo","environment":"test","dsn":mongo_dsn}
    call(admin,"/api/admin",mongo_conn,204)
    mongo_id=next(item["id"] for item in call(admin,"/api/admin")["connections"] if item["name"]==mongo_conn["name"])
    browse="/api/connections/browse"
    call(dba,browse,{"connection":mongo_id,"kind":"collections"},403)
    call(admin,"/api/admin",{"action":"grant","account":grant["account"],"connection":mongo_id,"allow":True},204)
    assert call(admin,"/api/admin/probe",{"connection":mongo_id})["outcome"]=="probe.ok"
    assert collection_name in call(dba,browse,{"connection":mongo_id,"kind":"collections"})["data"]["items"]
    assert call(dba,browse,{"connection":mongo_id,"kind":"indexes","collection":collection_name})["data"]["items"]
    predicate={"connection":mongo_id,"kind":"documents","collection":collection_name,"filter":{"order":{"$gte":1}},
               "projection":{"_id":0,"internal":0},"sort":{"order":1}}
    result=call(dba,browse,predicate)["data"]
    assert len(result["items"])==50 and result["next_offset"]==50,result
    assert result["items"][0]["nested"]["wide"]=={"$numberLong":"9007199254740993"},result
    assert "internal" not in result["items"][0]
    assert len(call(dba,browse,{**predicate,"offset":50})["data"]["items"])==4
    call(dba,browse,{**predicate,"filter":{"$or":[{"$where":"false"}]}},400)
    print("PASS M2: live MongoDB collections, indexes, projection, BSON precision, paging and authorization")


if probe_dsn:
    import io
    import zipfile
    from xml.etree import ElementTree
    from xml.sax.saxutils import escape

    def make_xlsx(sheet_name, rows):
        def column(index):
            text = ""
            index += 1
            while index:
                index, remainder = divmod(index - 1, 26)
                text = chr(65 + remainder) + text
            return text

        body = []
        for number, row in enumerate(rows, 1):
            cells = []
            for index, value in enumerate(row):
                reference = f"{column(index)}{number}"
                if value is None:
                    cells.append(f'<c r="{reference}"/>')
                elif isinstance(value, (int, float)):
                    cells.append(f'<c r="{reference}"><v>{value}</v></c>')
                else:
                    cells.append(f'<c r="{reference}" t="inlineStr"><is><t>{escape(str(value))}</t></is></c>')
            body.append(f'<row r="{number}">{"".join(cells)}</row>')
        worksheet = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
                     '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
                     f'<sheetData>{"".join(body)}</sheetData></worksheet>')
        workbook = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
                    '<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
                    'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">'
                    f'<sheets><sheet name="{escape(sheet_name)}" sheetId="1" r:id="rId1"/></sheets></workbook>')
        content_types = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
            '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
            '<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>'
            '</Types>')
        root_rels = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>'
            '</Relationships>')
        workbook_rels = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>'
            '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>'
            '</Relationships>')
        styles = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
            '<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>'
            '<fills count="1"><fill><patternFill patternType="none"/></fill></fills>'
            '<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>'
            '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>'
            '<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>'
            '</styleSheet>')
        buffer = io.BytesIO()
        with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("[Content_Types].xml", content_types)
            archive.writestr("_rels/.rels", root_rels)
            archive.writestr("xl/workbook.xml", workbook)
            archive.writestr("xl/_rels/workbook.xml.rels", workbook_rels)
            archive.writestr("xl/styles.xml", styles)
            archive.writestr("xl/worksheets/sheet1.xml", worksheet)
        return buffer.getvalue()

    def read_xlsx(content):
        namespace = {"m": "http://schemas.openxmlformats.org/spreadsheetml/2006/main"}
        with zipfile.ZipFile(io.BytesIO(content)) as archive:
            workbook = ElementTree.fromstring(archive.read("xl/workbook.xml"))
            name = workbook.find("m:sheets/m:sheet", namespace).get("name")
            shared = []
            if "xl/sharedStrings.xml" in archive.namelist():
                table = ElementTree.fromstring(archive.read("xl/sharedStrings.xml"))
                for item in table.findall("m:si", namespace):
                    shared.append("".join(node.text or "" for node in item.iter(
                        "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}t")))
            root = ElementTree.fromstring(archive.read("xl/worksheets/sheet1.xml"))
            rows = []
            for row in root.findall("m:sheetData/m:row", namespace):
                values = []
                for cell in row.findall("m:c", namespace):
                    kind = cell.get("t")
                    node = cell.find("m:v", namespace)
                    if kind == "inlineStr":
                        text = cell.find("m:is/m:t", namespace)
                        values.append(("text", text.text if text is not None and text.text is not None else None))
                    elif kind == "s":
                        values.append(("text", shared[int(node.text)] if node is not None and node.text else None))
                    else:
                        values.append(("number" if kind is None else kind, node.text if node is not None else None))
                rows.append(values)
        return name, rows

    def upload(path, fields, content):
        boundary = "dbwong" + secrets.token_hex(12)
        parts = [f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{value}\r\n'.encode()
                 for name, value in fields.items()]
        parts.append((f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="import.xlsx"\r\n'
                      'Content-Type: application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\r\n\r\n').encode())
        parts.append(content)
        parts.append(f"\r\n--{boundary}--\r\n".encode())
        request = urllib.request.Request(origin + path, b"".join(parts), {
            "Content-Type": f"multipart/form-data; boundary={boundary}", "Origin": origin})
        try:
            response = dba.open(request, timeout=30)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            body = json.load(response) if response.headers.get_content_type() == "application/json" else None
            return response.status, body

    def download(path, body, expected=200):
        request = urllib.request.Request(origin + path, json.dumps(body).encode(),
                                         {"Content-Type": "application/json", "Origin": origin})
        try:
            response = dba.open(request, timeout=60)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            assert response.status == expected, (path, response.status, expected)
            headers = {key.lower(): value for key, value in response.headers.items()}
            return response.read(), headers

    call(admin, "/api/admin", {**query_grant, "allow": True, "level": "ddl"}, 204)
    excel_table = "m3_excel_" + suffix
    workbench(f"CREATE TABLE {excel_table} (id int PRIMARY KEY, code text, "
              "amount numeric(10,2), exact numeric, note text)", "ddl")
    header = ["编号", "名称", "金额", "精确值", "备注"]
    good = [header,
            [1, "00123", 12.30, "12345678901234567890.123456789", "第一行"],
            [2, "000", 0.05, "0.1", "末行"],
            [3, "中文长编号", 12345678.90, "-0.000000000000000001", None]]
    good += [[100 + index, f"批量{index}", 1.50, "3.25", "跨页"] for index in range(60)]
    workbook_bytes = make_xlsx("数据", good)
    fields = {"connection": query_id, "sheet": "数据", "header_row": "1", "limit": "20"}
    status, preview = upload("/api/connections/excel/preview", fields, workbook_bytes)
    assert status == 200 and preview["columns"] == header, preview
    assert preview["total_rows"] == 63 and preview["truncated"], preview
    assert preview["sample_rows"][0][1] == "00123", preview

    base_fields = {"connection": query_id, "schema": "public", "table": excel_table,
                   "sheet": "数据", "header_row": "1", "empty_as_null": "1"}
    mapping = json.dumps([{"column": 0, "target": "id"}, {"column": 1, "target": "code"},
                          {"column": 2, "target": "amount"}, {"column": 3, "target": "exact"},
                          {"column": 4, "target": "note"}])
    status, dry = upload("/api/connections/excel/import",
                         {**base_fields, "apply": "0", "mapping": mapping}, workbook_bytes)
    assert status == 200 and dry["ok"] and dry["inserted"] == 0 and not dry["errors"], dry
    status, imported = upload("/api/connections/excel/import",
                              {**base_fields, "apply": "1", "mapping": mapping}, workbook_bytes)
    assert status == 200 and imported["ok"] and imported["inserted"] == 63, imported
    stored = workbench(f"SELECT id, code, amount, exact, note FROM {excel_table} ORDER BY id")
    assert stored["rows"][0] == ["1", "00123", "12.30", "12345678901234567890.123456789", "第一行"], stored
    assert stored["rows"][2][1] == "中文长编号" and stored["rows"][62][0] == "159", stored

    precision = [header, [1, "00123", 1234567890.12, "1", "超精度"]]
    status, rejected = upload("/api/connections/excel/import",
                              {**base_fields, "apply": "1", "mapping": mapping},
                              make_xlsx("数据", precision))
    assert status == 200 and not rejected["ok"], rejected
    assert rejected["errors"][0]["row"] == 2 and "整数位数" in rejected["errors"][0]["message"], rejected
    duplicate = [header, [200, "重复", 1.00, "1", "第一行"], [200, "重复", 2.00, "2", "重复主键"]]
    status, rolled = upload("/api/connections/excel/import",
                            {**base_fields, "apply": "1", "mapping": mapping},
                            make_xlsx("数据", duplicate))
    assert status == 200 and not rolled["ok"], rolled
    assert rolled["errors"][0]["row"] == 3, rolled
    assert workbench(f"SELECT count(*) FROM {excel_table}")["rows"] == [["63"]]

    export_fields = {"mode": "table", "connection": query_id, "schema": "public", "table": excel_table,
                     "header": True, "scope": "page", "offset": 0, "sort": "id"}
    content, headers = download("/api/connections/excel/export", export_fields)
    name, rows = read_xlsx(content)
    assert name == excel_table and headers["x-dbwong-rows"] == "50" and headers["x-dbwong-truncated"] == "0"
    assert [value for _, value in rows[0]] == ["id", "code", "amount", "exact", "note"], rows[0]
    assert rows[1][0][0] == "number" and rows[1][1] == ("text", "00123"), rows[1]
    assert rows[1][3] == ("text", "12345678901234567890.123456789"), rows[1]
    export_fields["scope"] = "all"
    content, headers = download("/api/connections/excel/export", export_fields)
    _, rows = read_xlsx(content)
    assert headers["x-dbwong-rows"] == "63" and len(rows) == 64, headers
    query_export = {"mode": "query", "connection": query_id, "sql": f"SELECT id, code FROM {excel_table} WHERE id < 5 ORDER BY id",
                    "header": True, "scope": "page", "sheet": "小结果"}
    content, headers = download("/api/connections/excel/export", query_export)
    name, rows = read_xlsx(content)
    assert name == "小结果" and len(rows) == 4 and rows[1][1] == ("text", "00123"), rows
    download("/api/connections/excel/export",
             {"mode": "query", "connection": query_id, "sql": f"DELETE FROM {excel_table}", "scope": "page"}, 403)

    call(admin, "/api/admin", {**query_grant, "allow": False}, 204)
    download("/api/connections/excel/export", export_fields, 403)
    status, _ = upload("/api/connections/excel/import",
                       {**base_fields, "apply": "1", "mapping": mapping}, workbook_bytes)
    assert status == 403, status
    call(admin, "/api/admin", {**creation, "name": suffix + "-m3-prod", "environment": "production"}, 204)
    prod_excel = next(item["id"] for item in call(admin, "/api/admin")["connections"]
                     if item["name"] == suffix + "-m3-prod")
    call(admin, "/api/admin", {"action": "grant", "account": grant["account"],
                               "connection": prod_excel, "allow": True, "level": "ddl"}, 204)
    status, _ = upload("/api/connections/excel/import",
                       {**base_fields, "connection": prod_excel, "apply": "1", "mapping": mapping},
                       workbook_bytes)
    assert status == 403, status
    call(admin, "/api/admin", {**query_grant, "allow": True, "level": "ddl"}, 204)
    workbench(f"DROP TABLE {excel_table}", "ddl")
    audit = call(admin, "/api/admin/audit")["events"]
    assert any(event["action"] == "excel.import.ok" for event in audit), audit
    assert any(event["action"] == "excel.import.failed" for event in audit), audit
    assert any(event["action"] == "excel.export.ok" and event["summary"] for event in audit), audit
    print("PASS M3: PostgreSQL XLSX preview, transactional import, precision and rollback, page/all export and audit")
