"""Loopback directory-only FTP peer for exported ShowItems calls."""
import socket
import socketserver
import threading


def exercise(submit, marker, wait, require, local):
    folders = {
        "/first": ["a.txt", "a b.txt", "z+2.txt"],
        "/second": ["a b.txt", "last.txt"],
        "/third": ["last.txt", "third.txt"],
    }
    visited = []

    class Peer(socketserver.StreamRequestHandler):
        def handle(self):
            def send(text):
                self.wfile.write((text + "\r\n").encode())

            send("220 Ready")
            cwd = None
            passive = None
            try:
                for line in self.rfile:
                    op, _, arg = line.decode().rstrip("\r\n").partition(" ")
                    if op == "USER":
                        send("331 Password")
                    elif op == "PASS":
                        send("230 OK")
                    elif op == "CWD":
                        cwd = arg.rstrip("/")
                        visited.append(cwd)
                        send("250 OK" if cwd in folders else "550 Not a directory")
                    elif op == "FEAT":
                        send("211-Features\r\n MLST type*;size*;\r\n211 End")
                    elif op == "EPSV":
                        passive = socket.create_server(("127.0.0.1", 0))
                        passive.settimeout(4)
                        send(f"229 Entering Extended Passive Mode (|||{passive.getsockname()[1]}|)")
                    elif op == "MLSD" and cwd in folders and passive:
                        send("150 Start")
                        with passive.accept()[0] as data:
                            for name in folders[cwd]:
                                data.sendall(f"type=file;size=4; {name}\r\n".encode())
                        send("226 Done")
                    elif op == "QUIT":
                        send("221 Bye")
                        break
                    elif op == "TYPE":
                        send("200 OK")
                    else:
                        send("502 Unsupported")
            finally:
                if passive:
                    passive.close()

    with socketserver.ThreadingTCPServer(("127.0.0.1", 0), Peer) as server:
        server.daemon_threads = True
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            base = f"ftp://anonymous@127.0.0.1:{server.server_address[1]}"
            marker("capture").touch()
            submit("ShowItems", [base+"/first/a%20b.txt", base+"/second/last.txt",
                                 base+"/first/z+2.txt", base+"/first/a%20b.txt",
                                 base+"/third/missing.txt", base+"/third/third.txt"])
            first = wait(lambda s: sorted(s.get("remoteSelected", [])) == ["a b.txt", "z+2.txt"]
                         and not marker("capture").exists())
            require(first["remoteCurrent"] == 0 and first["remoteCount"] == 3, first)
            require(visited == ["/first"], visited)
            require(not first["downloadVisible"] and first["location"].startswith("archive:"), first)
            marker("escape").touch()
            second = wait(lambda s: s.get("remoteSelected") == ["last.txt"])
            require(second["remoteCurrent"] == 1 and second["remoteCount"] == 2, second)
            require(visited == ["/first", "/second"], visited)
            marker("escape").touch()
            third = wait(lambda s: s.get("remoteSelected") == ["third.txt"] and s.get("remoteMissing"))
            require(third["remoteCurrent"] == 1 and visited == ["/first", "/second", "/third"], visited)
            marker("escape").touch()
            wait(lambda s: not s["storage"])
            submit("ShowItems", [base+"/absent/no.txt", base+"/first/z+2.txt"])
            recovered = wait(lambda s: s.get("remoteSelected") == ["z+2.txt"])
            require(not recovered["remoteMissing"] and visited[-2:] == ["/absent", "/first"], visited)
            marker("escape").touch()
            wait(lambda s: not s["storage"])
            submit("ShowFolders", [local])
            wait(lambda s: not s["busy"] and not s["location"].startswith("archive:"))
            submit("ShowFolders", [base+"/second"])
            folder = wait(lambda s: s.get("remoteCount") == 2 and s.get("downloadVisible"))
            require(not folder["remoteSelected"] and visited[-1] == "/second", folder)
            marker("escape").touch()
            wait(lambda s: not s["storage"])
            print("PASS ShowItems FTP parent, escaped names, grouped selection and queued directory")
        finally:
            server.shutdown()
