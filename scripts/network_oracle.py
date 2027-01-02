"""Audit outbound IP syscalls in controlled sessions, not general packet capture."""
from pathlib import Path
import re
import subprocess
import sys
import tempfile

TRACE = ["strace", "-f", "-qq", "-yy", "-s", "0", "-e",
         "trace=execve,socket,connect,sendto,sendmsg,sendmmsg,write,writev,sendfile,splice"]
CALL = re.compile(r"\b(socket|connect|sendto|sendmsg|sendmmsg|write|writev|sendfile|splice)\(")
IP = re.compile(r"\bAF_INET6?\b|<(?:TCP|UDP|RAW)v?6?:")
CASES = ("nav", "properties", "gallery", "preferences", "recovery", "search")


def hits(path):
    # A non-dumpable Qt process may expose only the pointer to sockaddr.
    # socket's domain is passed by value, even with an opaque destination.
    text = path.read_text(errors="replace")
    if not re.search(r"execve\(.*\)\s+= 0$", text, re.M):
        raise ValueError(f"no successful traced exec: {path}")
    return [match[1] for line in text.splitlines()
            if (match := CALL.search(line)) and IP.search(line)]


def controls(root):
    # No external services. A connected TCP client and unconnected datagrams
    # exercise different argument layouts. UNIX IPC must stay silent.
    program = """
import socket as s
a,b=s.socketpair()
a.send(b'x')
b.recv(1)
if __import__('sys').argv[1]=='local': quit()
server=s.socket()
server.bind(('127.0.0.1',0))
server.listen(1)
client=s.create_connection(server.getsockname(),timeout=3)
for family,addr in [(s.AF_INET,'127.0.0.1'),(s.AF_INET6,'::1')]:
    with s.socket(family,s.SOCK_DGRAM) as receiver, s.socket(family,s.SOCK_DGRAM) as sender:
        receiver.bind((addr,0))
        sender.sendto(b'x',receiver.getsockname())
        sender.sendmsg([b'x'],[],0,receiver.getsockname())
"""
    for mode in ("local","outbound"):
        path = root / (mode+".strace")
        subprocess.run([*TRACE,"-o",path,"--",sys.executable,"-B","-c",program,mode],
                       timeout=20,check=True)
        calls = hits(path)
        if mode=="local" and calls:
            raise ValueError("false positive on UNIX sockets")
        if mode=="outbound":
            if "connect" not in calls:
                raise ValueError("missing TCP control")
            for family in ("AF_INET,", "AF_INET6,"):
                for call in ("sendto(", "sendmsg("):
                    if not any(call in line and family in line and IP.search(line)
                               for line in path.read_text().splitlines()) or calls.count(call[:-1])<2:
                        raise ValueError(f"missed control: {family} {call}")
    print("PASS network controls: TCP, UDP4/6 sendto+sendmsg, UNIX")


if __name__=="__main__":
    with tempfile.TemporaryDirectory(dir=__import__("os").getenv("TMPDIR","/var/tmp")) as tmp:
        controls(Path(tmp))
