use tokio::sync::broadcast;
use tokio_stream::wrappers::ReceiverStream;

use kokoro_proto::common::Position;
use kokoro_proto::engine::TradeExecution;

/// Subscribe to the position broadcast channel and bridge into a gRPC stream.
pub fn position_stream(
    position_tx: &broadcast::Sender<Position>,
) -> ReceiverStream<Result<Position, tonic::Status>> {
    let (tx, rx) = tokio::sync::mpsc::channel(32);
    let mut broadcast_rx = position_tx.subscribe();

    tokio::spawn(async move {
        loop {
            match broadcast_rx.recv().await {
                Ok(pos) => {
                    if tx.send(Ok(pos)).await.is_err() {
                        break; // client disconnected
                    }
                }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("Position stream lagged by {} messages", n);
                    continue;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    ReceiverStream::new(rx)
}

/// Subscribe to the trade broadcast channel and bridge into a gRPC stream.
pub fn trade_stream(
    trade_tx: &broadcast::Sender<TradeExecution>,
) -> ReceiverStream<Result<TradeExecution, tonic::Status>> {
    let (tx, rx) = tokio::sync::mpsc::channel(32);
    let mut broadcast_rx = trade_tx.subscribe();

    tokio::spawn(async move {
        loop {
            match broadcast_rx.recv().await {
                Ok(trade) => {
                    if tx.send(Ok(trade)).await.is_err() {
                        break; // client disconnected
                    }
                }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    tracing::warn!("Trade stream lagged by {} messages", n);
                    continue;
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    ReceiverStream::new(rx)
}
