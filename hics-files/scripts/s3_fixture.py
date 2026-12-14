"""Loopback S3 HTTP contract fixture, not a substitute for MinIO."""

import os
import secrets
import subprocess
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlsplit

from dav_fixture import check_tls, test_tls
from private_keyring import isolated


def exercise(env, binary, case):
    if os.getenv("HICS_TEST_MINIO") == "1":
        return minio_case(env, binary, case)
    tls, ca = test_tls(env, case)
    secret = secrets.token_hex(24)
    pages = []
    reads = []

    def obj(key):
        return (
            f"<Contents><Key>{key}</Key><Size>6</Size>"
            '<ETag>"test"</ETag><LastModified>2026-01-02T00:00:00Z</LastModified></Contents>'
        )

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            check_tls(self.connection, env)
            assert self.headers.get("Authorization", "").startswith(
                "AWS4-HMAC-SHA256 Credential=fixture/"
            )
            url = urlsplit(self.path)
            if url.path == "/fixture/docs/test.txt":
                assert self.headers.get("If-Match") == '"test"'
                reads.append(url.path)
                body = b"hello\n"
            else:
                assert url.path.rstrip("/") == "/fixture"
                query = parse_qs(url.query, keep_blank_values=True)
                assert query["list-type"] == ["2"] and query["delimiter"] == ["/"]
                assert query["max-keys"] == ["1000"]
                prefix = query["prefix"][0]
                if prefix:
                    assert prefix == "docs/" and "continuation-token" not in query
                    items = obj("docs/") + obj("docs/test.txt")
                else:
                    page = len(pages) % 10
                    assert len(pages) < 20
                    assert query.get("continuation-token") == (
                        [f"next+/{page}="] if page else None
                    )
                    pages.append(page)
                    items = (
                        ""
                        if page
                        else "<CommonPrefixes><Prefix>docs/</Prefix></CommonPrefixes>"
                    )
                    items += "".join(
                        obj(f"key-{i:05}")
                        for i in range(max(0, page * 1000 - 1), (page + 1) * 1000 - 1)
                    )
                    if page < 9:
                        items += f"<NextContinuationToken>next+/{page + 1}=</NextContinuationToken>"
                body = f"<ListBucketResult>{items}</ListBucketResult>".encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Last-Modified", "Fri, 02 Jan 2026 00:00:00 GMT")
            self.send_header("ETag", '"test"')
            self.end_headers()
            self.wfile.write(body)

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            env.update(
                HICS_S3_PORT=str(server.server_port),
                HICS_S3_FIXTURE=secret,
                SSL_CERT_FILE=str(ca),
                NO_PROXY="127.0.0.1",
                no_proxy="127.0.0.1",
            )
            with isolated(env, case):
                run = subprocess.run(
                    [binary, "--smoke-test"],
                    env=env,
                    capture_output=True,
                    timeout=45,
                    check=False,
                )
        finally:
            server.shutdown()
            thread.join()
    verify(run, secret, case)
    assert len(pages) == 20 and len(reads) == 3


def verify(run, secret, case):
    transcript = run.stdout + run.stderr
    assert secret.encode() not in transcript
    assert run.returncode == 0 and b"PASS: S3 browse and read" in transcript, (
        transcript[-900:]
    )
    assert b"hics-fm-qml:" not in transcript
    for folder in ("config", "state"):
        for path in (case / folder).rglob("*"):
            if path.is_file() and not path.is_symlink():
                assert secret.encode() not in path.read_bytes()


def minio_case(env, binary, case):
    import io
    import shutil
    import time
    from concurrent.futures import ThreadPoolExecutor

    import urllib3
    from minio import Minio

    lab = case / "minio"
    lab.mkdir(mode=0o700)
    certs = lab / "certs"
    certs.mkdir(mode=0o700)
    _, ca = test_tls(env, case, certs)
    secret = secrets.token_hex(24)
    image = "bitnamilegacy/minio@sha256:451fe6858cb770cc9d0e77ba811ce287420f781c7c1b806a386f6896471a349c"
    cid = subprocess.check_output(
        [
            "docker",
            "run",
            "-d",
            "--user",
            f"{os.getuid()}:{os.getgid()}",
            "--cap-drop=ALL",
            "-p",
            "127.0.0.1::9000",
            "-v",
            f"{lab}:/lab",
            "-e",
            "MINIO_ROOT_USER=fixture",
            "-e",
            "MINIO_ROOT_PASSWORD",
            "-e",
            "HOME=/lab",
            "-e",
            "MINIO_BROWSER=off",
            "--entrypoint",
            "/opt/bitnami/minio/bin/minio",
            image,
            "server",
            "--certs-dir",
            "/lab/certs",
            "/lab/data",
        ],
        env=os.environ | {"MINIO_ROOT_PASSWORD": secret},
        text=True,
    ).strip()
    try:
        port = (
            subprocess.check_output(["docker", "port", cid, "9000"], text=True)
            .strip()
            .split(":")[-1]
        )
        pool = urllib3.PoolManager(
            maxsize=8,
            cert_reqs="CERT_REQUIRED",
            ca_certs=str(ca),
            timeout=urllib3.Timeout(connect=3, read=10),
            retries=False,
        )
        endpoint = f"127.0.0.1:{port}"
        deadline = time.monotonic() + 20
        last = None
        while time.monotonic() < deadline:
            try:
                if (
                    pool.request("GET", f"https://{endpoint}/minio/health/ready").status
                    == 200
                ):
                    break
            except urllib3.exceptions.HTTPError as error:
                last = error
            time.sleep(0.1)
        else:
            raise TimeoutError("MinIO readiness") from last
        client = Minio(
            endpoint,
            "fixture",
            secret,
            secure=True,
            region="us-east-1",
            http_client=pool,
        )
        from minio.versioningconfig import ENABLED, VersioningConfig

        client.make_bucket("fixture")
        client.set_bucket_versioning("fixture", VersioningConfig(ENABLED))

        def seed(i):
            name = "docs/test.txt" if i == 9999 else f"key-{i:05}"
            client.put_object("fixture", name, io.BytesIO(b"hello\n"), 6)

        with ThreadPoolExecutor(max_workers=8) as workers:
            for _ in workers.map(seed, range(10000)):
                pass
        assert sum(1 for _ in client.list_objects("fixture", recursive=True)) == 10000
        env.update(
            HICS_S3_VERSIONED="1",
            HICS_S3_PORT=port,
            HICS_S3_FIXTURE=secret,
            SSL_CERT_FILE=str(ca),
            NO_PROXY="127.0.0.1",
            no_proxy="127.0.0.1",
        )
        with isolated(env, case):
            run = subprocess.run(
                [binary, "--smoke-test"],
                env=env,
                capture_output=True,
                timeout=50,
                check=False,
            )
        verify(run, secret, case)
        versions = list(client.list_objects("fixture", prefix="docs/", include_version=True))
        assert [item.object_name for item in versions] == ["docs/new name.txt"]
        response = client.get_object("fixture", "docs/new name.txt")
        try:
            assert response.read() == b"hello\n"
        finally:
            response.close()
            response.release_conn()
        subprocess.run([binary.parent / "examples/s3_race"], env=env, check=True, timeout=25)
        print("PASS: MinIO HTTPS, 10000 keys and private keyring")
    finally:
        subprocess.run(
            ["docker", "rm", "-fv", cid], check=True, stdout=subprocess.DEVNULL
        )
        shutil.rmtree(lab)
