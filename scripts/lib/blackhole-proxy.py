#!/usr/bin/env python3
"""TCP 중계 — 클라이언트가 보낸 바이트에 표식이 나오면 그 접속의 서버 → 클라이언트 응답만 버린다(소켓은 열어 둔다).
방화벽/NAT가 조용한 접속을 버린 상황의 모의(docs/134). 사용: blackhole-proxy.py <듣는 포트> <서버 포트> <표식>"""
import socket, sys, threading

listen, upstream, mark = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3].encode()


def serve(client):
    server = socket.create_connection(("127.0.0.1", upstream))
    lost = threading.Event()

    def up():
        tail = b""
        while data := client.recv(65536):
            if mark in tail + data:
                lost.set()
                print("blackhole on", flush=True)
            tail = data[-len(mark):]
            server.sendall(data)
        server.close()

    def down():
        while data := server.recv(65536):
            if not lost.is_set():
                client.sendall(data)
        if not lost.is_set():
            client.close()

    for f in (up, down):
        threading.Thread(target=quiet, args=(f,), daemon=True).start()


def quiet(f):
    try:
        f()
    except OSError:
        pass


s = socket.socket()
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("127.0.0.1", listen))
s.listen(16)
while True:
    serve(s.accept()[0])
