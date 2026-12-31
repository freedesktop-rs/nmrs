# Async Runtime Support

nmrs is built on async Rust and uses [`zbus`](https://docs.rs/zbus) for D-Bus communication. By default, `zbus` uses `async-io`, so the examples below can use different runtimes.

## Tokio (Recommended)

Tokio is the most commonly used runtime and the one used in all examples:

```rust
use nmrs::NetworkManager;

#[tokio::main]
async fn main() -> nmrs::Result<()> {
    let nm = NetworkManager::new().await?;
    let networks = nm.list_networks(None).await?;
    println!("{} networks found", networks.len());
    Ok(())
}
```

Add to your `Cargo.toml`:

```toml
[dependencies]
nmrs = "3.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

### Using Tokio for D-Bus I/O

If your application already runs on Tokio, you can use it for D-Bus I/O too.
Disable the default features to avoid pulling in `async-io` and the `zbus`
blocking API. Use this dependency declaration in your Cargo manifest.

```toml
nmrs = { version = "3", default-features = false, features = ["tokio"] }
```

Cargo combines features across dependencies. If you depend on `zbus` directly,
disable its defaults and enable `tokio` there too. Use `cargo tree -e features -i zbus`
to check whether another dependency enables `async-io`.

### Single-Threaded Tokio

For lightweight applications, you can use the current-thread runtime:

```rust
#[tokio::main(flavor = "current_thread")]
async fn main() -> nmrs::Result<()> {
    let nm = nmrs::NetworkManager::new().await?;
    // ...
    Ok(())
}
```

## async-std

```rust
use nmrs::NetworkManager;

#[async_std::main]
async fn main() -> nmrs::Result<()> {
    let nm = NetworkManager::new().await?;
    let networks = nm.list_networks(None).await?;
    println!("{} networks found", networks.len());
    Ok(())
}
```

```toml
[dependencies]
nmrs = "3.1"
async-std = { version = "1", features = ["attributes"] }
```

## smol

```rust
use nmrs::NetworkManager;

fn main() -> nmrs::Result<()> {
    smol::block_on(async {
        let nm = NetworkManager::new().await?;
        let networks = nm.list_networks(None).await?;
        println!("{} networks found", networks.len());
        Ok(())
    })
}
```

```toml
[dependencies]
nmrs = "3.1"
smol = "2"
```

## GLib/GTK (for GUI applications)

When building GTK4 applications, use the GLib main context:

```rust
use nmrs::NetworkManager;

// Inside a GTK application's async context
glib::MainContext::default().spawn_local(async {
    let nm = NetworkManager::new().await.unwrap();

    let networks = nm.list_networks(None).await.unwrap();
    for net in &networks {
        println!("{}: {}%", net.ssid, net.strength.unwrap_or(0));
    }
});
```

## How It Works

When you call `NetworkManager::new().await`, `zbus` connects to the system bus. With the `tokio` feature, run this call and subsequent D-Bus operations inside a Tokio runtime with I/O enabled.

The `NetworkManager` struct is `Clone` and `Send`, so you can share it across tasks regardless of which runtime you use.

## Thread Safety

`NetworkManager` is:

- **`Clone`** — clones share the same D-Bus connection (cheap)
- **`Send`** — can be moved across threads
- **`Sync`** — can be shared via `Arc` (though `Clone` is usually simpler)

However, **concurrent connection operations are not supported**. Don't call `connect()` from multiple tasks simultaneously. Use `is_connecting()` to check if a connection is in progress.

## Next Steps

- [Custom Timeouts](./timeouts.md) – configure operation timeouts
- [D-Bus Architecture](./dbus.md) – understand the D-Bus layer
