# Loopback TCP peers

Run `cargo test --locked --test listener` on a host that permits local TCP
listeners. Each successful bind returns a ready listener on 127.0.0.1 with
an OS-assigned port. Give the client only `ready_addr()`. Keep the listener
alive until accept so another process cannot claim the port between steps.
No startup delay or probe connection is needed.

From a top-level integration test, a one-connection peer can start like this.

```rust
#[path = "common/listener.rs"]
pub mod listener;

use listener::LoopbackListener;
use std::{io, net::TcpStream, time::Duration};

fn accept_peer(listener: LoopbackListener) -> io::Result<TcpStream> {
    listener.accept(Duration::from_secs(3))
}
```

Bind before starting the client. Move the listener into a scoped thread
running the peer and use `TcpStream::connect_timeout` on the client side.
Join the peer and check its result. Returning from `accept_peer` drops the
listener even on error. The returned stream closes separately when dropped.
For multiple connections, borrow the listener and limit the number of accepts.

For a TLS peer, wrap the accepted stream with the test server's TLS adapter.
Use a synthetic certificate covering the loopback IP and configure the client
with a test-only trust root. Keep identity verification enabled and avoid
changes to system trust. Set client read and write timeouts too. The accepted
stream's timeouts apply per blocking operation. Bound total handshake and
script time separately with a monotonic deadline and limit bytes and steps.
Use synthetic data only, as other local processes can connect.
