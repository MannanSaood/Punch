# Punch sidecar operation API

All routes bind to loopback. Operation names use 1–64 ASCII letters, digits, `.`, `_`, or `-`. A name identifies one operation for its lifetime; starting a duplicate returns `409 duplicate_session`. Long-running starts return `202` and can be observed with `GET /session/{name}` or `/ws`.

JSON errors have the stable shape `{"error":{"code":"...","message":"..."}}`. Invalid input is `400`, disallowed browser origins are `403`, unknown sessions are `404`, duplicate or state-conflicting operations are `409`, request bodies over 64 KiB are `413`, and capacity exhaustion is `429`.

Every client must present the per-process capability printed at startup. HTTP clients send `Authorization: Bearer <token>`. WebSocket clients use the `punch-token.<token>` subprotocol so the credential is not placed in a URL. Browser requests additionally require an HTTP(S) loopback origin (`localhost`, `127.0.0.1`, or `::1`); precise CORS preflights permit the authorization header only for those origins. Active sessions are capped at 256 and WebSocket subscribers at 32.

## Codes and uses

Every code looks like `7421-K7M-Q2X`. Operations that make a code accept `uses: null | positive integer`: the number of sessions, one after another. The default is one (`T-No`); more than one is reported as `Q-No`. A session that breaks off because the connection was lost does not use the code up. A pipe has exactly one receiver. `uses: 0` and unknown fields return `400`.

A code works while its operation is running. `generate` hosts a chat session: it returns once the server has assigned the code and keeps waiting for the other device until it is cancelled.

## JSON operations

```text
POST /session/{name}/generate
{"uses":null}

POST /session/{name}/connect
{"code":"7421-K7M-Q2X","log":false}

POST /session/{name}/send
{"path":"C:/data/video.mp4","uses":null}

POST /session/{name}/receive
{"code":"7421-K7M-Q2X","destination":"C:/data/downloads"}

POST /session/{name}/forward
{"port":8096,"protocol":"tcp","uses":null}

POST /session/{name}/forward-connect
{"code":"7421-K7M-Q2X","local_port":8097}

POST /session/{name}/consent
{"decision":"accept"} or {"decision":"reject"}

POST /session/{name}/cancel
{}
```

`protocol` is `tcp`, `udp`, or `both`; `local_port` may be omitted to let the core choose a loopback port, which is then reported as `local_port` in the session metadata and in a `session_state_changed` event. Receive, forward, and forward-connect enter `waiting_for_consent`; only an accepted consent request starts the core operation. Rejection is terminal. Pipe receive carries its explicit consent decision in its initial request.

Operation responses have this stable shape (the code is omitted until known):

```json
{"name":"homeserver","code":"7421-K7M-Q2X","token_type":"T-No","state":"waiting"}
```

## Streaming pipes

Pipe transport is HTTP and is streaming in both directions.

```text
POST /session/{name}/pipe-send
Content-Type: application/octet-stream
<streaming request body>

POST /session/{name}/pipe-recv
Content-Type: application/json
{"code":"7421-K7M-Q2X","decision":"accept"}

200 Content-Type: application/octet-stream
<streaming response body>
```

The request-body adapter and response-body adapter use bounded buffers, preserve Tokio/HTTP backpressure, and do not collect the stream in memory. Cancelling the session propagates into the `punch-core` operation handle. A disconnected pipe receiver closes the bounded writer and causes the operation to terminate; a disconnected pipe sender drops its body stream and terminates the underlying send.

## Events

WebSocket events use `{sequence,event,name,timestamp,data}`. Supported operation events include `session_connected`, `transfer_progress`, `forward_stream`, `session_failed`, `session_cancelled`, and state changes. Transfer progress data contains only percentage and byte counts. Session events omit codes, payloads, local paths, clipboard content, and arbitrary metadata.

Live events are deliberately lossy under backpressure. Each subscriber has a 256-event buffer. A lagging subscriber receives `resync_required` with the number of dropped events and a current, non-sensitive session summary. Clients can always resynchronize with `GET /session/{name}` or `GET /sessions`. Events are serialized in process-local `sequence` order. A socket that cannot accept an event within five seconds is closed; ping frames receive pong frames.

## Lifecycle and shutdown

A name cannot be reused while an older operation with that name is still cleaning up. Cancellation is cooperative for two seconds, then an unresponsive core operation is aborted. Delete waits up to three seconds for cleanup. Completed snapshots are bounded to the 1,024 most recently updated terminal sessions.

Graceful shutdown signals HTTP serving to stop, rejects operation creation that races with shutdown, cancels active sessions, allows up to five seconds for cleanup (including active-state deregistration and mandatory local log writes), aborts stragglers, closes WebSockets, and releases the listener.
