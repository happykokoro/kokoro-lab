#[cfg(test)]
#[allow(clippy::module_inception)]
mod tests {
    use crate::adapter::DataSourceAdapter;
    use crate::adapters::csv::{CsvColumnMap, CsvFileSource};
    use crate::adapters::jsonl::JsonlFileSource;
    use crate::types::*;
    use std::io::Write;

    #[test]
    fn test_jsonl_parse_batch() {
        let data = r#"{"source":"test","asset":"SOL","timestamp_ms":1000,"asset_class":"crypto_dex","event_type":"swap","payload":{"amount":42}}
{"source":"test","asset":"ETH","timestamp_ms":2000,"asset_class":"crypto_cex","event_type":"trade","payload":{"amount":99}}
"#;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.jsonl");
        std::fs::write(&path, data).unwrap();

        let source = JsonlFileSource::new(path);
        let events = source.parse_batch(data.as_bytes(), DataFormat::Jsonl);

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].asset, "SOL");
        assert_eq!(events[0].event_type, "swap");
        assert_eq!(events[0].timestamp_ms, 1000);
        assert_eq!(events[1].asset, "ETH");
        assert_eq!(events[1].timestamp_ms, 2000);
    }

    #[test]
    fn test_jsonl_parse_batch_skips_bad_lines() {
        let data = r#"{"source":"test","asset":"SOL","timestamp_ms":1000,"asset_class":"crypto_dex","event_type":"swap","payload":{}}
not valid json
{"source":"test","asset":"ETH","timestamp_ms":2000,"asset_class":"crypto_cex","event_type":"trade","payload":{}}
"#;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.jsonl");
        std::fs::write(&path, data).unwrap();

        let source = JsonlFileSource::new(path);
        let events = source.parse_batch(data.as_bytes(), DataFormat::Jsonl);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn test_jsonl_parse_batch_empty_lines() {
        let data = "\n\n";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.jsonl");
        std::fs::write(&path, data).unwrap();

        let source = JsonlFileSource::new(path);
        let events = source.parse_batch(data.as_bytes(), DataFormat::Jsonl);
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn test_csv_parse_batch_default_columns() {
        let csv_data = "timestamp,open,high,low,close,volume\n\
                        1000,100.0,105.0,99.0,103.0,5000\n\
                        2000,103.0,108.0,102.0,107.0,6000\n";

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.csv");
        std::fs::write(&path, csv_data).unwrap();

        let source = CsvFileSource::new(path, None);
        let events = source.parse_batch(csv_data.as_bytes(), DataFormat::Csv);

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_type, "price_update");
        assert_eq!(events[0].timestamp_ms, 1000);
        assert_eq!(events[0].payload["open"], 100.0);
        assert_eq!(events[0].payload["high"], 105.0);
        assert_eq!(events[0].payload["close"], 103.0);
        assert_eq!(events[0].payload["volume"], 5000.0);
        assert_eq!(events[1].timestamp_ms, 2000);
        assert_eq!(events[1].payload["close"], 107.0);
    }

    #[test]
    fn test_csv_parse_batch_custom_columns() {
        let csv_data = "ts,o,h,l,c\n\
                        3000,50.0,55.0,49.0,53.0\n";

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("custom.csv");
        std::fs::write(&path, csv_data).unwrap();

        let column_map = CsvColumnMap {
            timestamp: "ts".into(),
            open: "o".into(),
            high: "h".into(),
            low: "l".into(),
            close: "c".into(),
            volume: None,
        };

        let source = CsvFileSource::new(path, Some(column_map));
        let events = source.parse_batch(csv_data.as_bytes(), DataFormat::Csv);

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].timestamp_ms, 3000);
        assert_eq!(events[0].payload["open"], 50.0);
        assert_eq!(events[0].payload["volume"], 0.0); // no volume column
    }

    #[test]
    fn test_csv_parse_batch_missing_columns() {
        let csv_data = "foo,bar\n1,2\n";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.csv");
        std::fs::write(&path, csv_data).unwrap();

        let source = CsvFileSource::new(path, None);
        let events = source.parse_batch(csv_data.as_bytes(), DataFormat::Csv);
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn test_event_filter_default() {
        let filter = EventFilter::default();
        assert!(filter.asset_class.is_none());
        assert!(filter.asset.is_none());
        assert!(filter.source.is_none());
    }

    #[test]
    fn test_asset_class_serde_roundtrip() {
        let classes = vec![
            AssetClass::CryptoDex,
            AssetClass::CryptoCex,
            AssetClass::PredictionMarket,
            AssetClass::Equity,
            AssetClass::Forex,
            AssetClass::Custom,
        ];
        for class in classes {
            let json = serde_json::to_string(&class).unwrap();
            let back: AssetClass = serde_json::from_str(&json).unwrap();
            assert_eq!(class, back);
        }
    }

    #[test]
    fn test_market_event_serde_roundtrip() {
        let event = MarketEvent {
            source: "test".into(),
            asset: "SOL".into(),
            timestamp_ms: 12345,
            asset_class: "crypto_dex".into(),
            event_type: "swap".into(),
            payload: serde_json::json!({"amount": 100}),
        };
        let json = serde_json::to_string(&event).unwrap();
        let back: MarketEvent = serde_json::from_str(&json).unwrap();
        assert_eq!(back.source, "test");
        assert_eq!(back.asset, "SOL");
        assert_eq!(back.timestamp_ms, 12345);
        assert_eq!(back.payload["amount"], 100);
    }

    #[tokio::test]
    async fn test_jsonl_file_source_run() {
        use crate::bus::EventBus;
        use async_trait::async_trait;
        use futures::Stream;
        use std::pin::Pin;
        use std::sync::Mutex;

        struct CollectorBus {
            events: Mutex<Vec<MarketEvent>>,
        }

        #[async_trait]
        impl EventBus for CollectorBus {
            async fn publish(&self, event: &MarketEvent) -> Result<(), BusError> {
                self.events.lock().unwrap().push(event.clone());
                Ok(())
            }
            async fn subscribe(
                &self,
                _filter: EventFilter,
            ) -> Result<Pin<Box<dyn Stream<Item = MarketEvent> + Send>>, BusError> {
                Ok(Box::pin(futures::stream::empty()))
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run_test.jsonl");
        {
            let mut f = std::fs::File::create(&path).unwrap();
            writeln!(f, r#"{{"source":"s","asset":"A","timestamp_ms":1,"asset_class":"c","event_type":"e","payload":{{}}}}"#).unwrap();
            writeln!(f, r#"{{"source":"s","asset":"B","timestamp_ms":2,"asset_class":"c","event_type":"e","payload":{{}}}}"#).unwrap();
        }

        let source = JsonlFileSource::new(path);
        let bus = std::sync::Arc::new(CollectorBus {
            events: Mutex::new(Vec::new()),
        });
        source.run(bus.clone()).await.unwrap();

        let collected = bus.events.lock().unwrap();
        assert_eq!(collected.len(), 2);
        assert_eq!(collected[0].asset, "A");
        assert_eq!(collected[1].asset, "B");
    }

    #[tokio::test]
    async fn test_csv_file_source_run() {
        use crate::bus::EventBus;
        use async_trait::async_trait;
        use futures::Stream;
        use std::pin::Pin;
        use std::sync::Mutex;

        struct CollectorBus {
            events: Mutex<Vec<MarketEvent>>,
        }

        #[async_trait]
        impl EventBus for CollectorBus {
            async fn publish(&self, event: &MarketEvent) -> Result<(), BusError> {
                self.events.lock().unwrap().push(event.clone());
                Ok(())
            }
            async fn subscribe(
                &self,
                _filter: EventFilter,
            ) -> Result<Pin<Box<dyn Stream<Item = MarketEvent> + Send>>, BusError> {
                Ok(Box::pin(futures::stream::empty()))
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("run_test.csv");
        std::fs::write(
            &path,
            "timestamp,open,high,low,close,volume\n1000,10.0,11.0,9.0,10.5,100\n",
        )
        .unwrap();

        let source = CsvFileSource::new(path, None);
        let bus = std::sync::Arc::new(CollectorBus {
            events: Mutex::new(Vec::new()),
        });
        source.run(bus.clone()).await.unwrap();

        let collected = bus.events.lock().unwrap();
        assert_eq!(collected.len(), 1);
        assert_eq!(collected[0].event_type, "price_update");
        assert_eq!(collected[0].payload["close"], 10.5);
    }
}
