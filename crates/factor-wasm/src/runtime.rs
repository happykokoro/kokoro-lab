use anyhow::Result;
use factor_core::{AlphaSignal, FactorInput};
use wasmtime::{Engine, Instance, Linker, Module, Store};

/// Resource limits for WASM factor execution.
#[derive(Debug, Clone)]
pub struct WasmLimits {
    /// Maximum memory (bytes). Default: 16 MB.
    pub max_memory_bytes: usize,
    /// Maximum execution fuel (instructions). Default: 1_000_000.
    pub max_fuel: u64,
}

impl Default for WasmLimits {
    fn default() -> Self {
        Self {
            max_memory_bytes: 16 * 1024 * 1024,
            max_fuel: 1_000_000,
        }
    }
}

/// A WASM-based factor that implements the AlphaFactor trait.
/// Wraps a wasmtime instance with the factor-sdk ABI.
pub struct WasmFactor {
    name: String,
    _engine: Engine,
    _module: Module,
    store: Store<()>,
    instance: Instance,
    warmup: bool,
    limits: WasmLimits,
}

impl WasmFactor {
    /// Load a WASM factor from bytes.
    pub fn from_bytes(wasm_bytes: &[u8], limits: WasmLimits) -> Result<Self> {
        let mut config = wasmtime::Config::new();
        config.consume_fuel(true);

        let engine = Engine::new(&config)?;
        let module = Module::new(&engine, wasm_bytes)?;

        let linker = Linker::new(&engine);
        let mut store = Store::new(&engine, ());
        store.set_fuel(limits.max_fuel)?;

        let instance = linker
            .instantiate(&mut store, &module)
            ?;

        // Call factor_init to set up the factor
        let init = instance
            .get_typed_func::<(), ()>(&mut store, "factor_init")
            ?;
        init.call(&mut store, ())?;

        // Read the factor name
        let name = Self::read_factor_name(&instance, &mut store)?;

        Ok(Self {
            name,
            _engine: engine,
            _module: module,
            store,
            instance,
            warmup: false,
            limits,
        })
    }

    fn read_factor_name(instance: &Instance, store: &mut Store<()>) -> Result<String> {
        let name_ptr_fn = instance
            .get_typed_func::<(), u32>(&mut *store, "factor_name_ptr")
            ?;
        let name_len_fn = instance
            .get_typed_func::<(), u32>(&mut *store, "factor_name_len")
            ?;

        let ptr = name_ptr_fn.call(&mut *store, ())? as usize;
        let len = name_len_fn.call(&mut *store, ())? as usize;

        if ptr == 0 || len == 0 {
            return Ok("unnamed-wasm-factor".to_string());
        }

        let memory = instance
            .get_memory(&mut *store, "memory")
            .ok_or_else(|| anyhow::anyhow!("missing memory export"))?;
        let data = memory.data(&*store);

        if ptr + len > data.len() {
            return Ok("unnamed-wasm-factor".to_string());
        }

        let name_bytes = &data[ptr..ptr + len];
        Ok(String::from_utf8_lossy(name_bytes).to_string())
    }
}

impl factor_core::AlphaFactor for WasmFactor {
    fn name(&self) -> &str {
        &self.name
    }

    fn process(&mut self, _input: &FactorInput) -> Option<AlphaSignal> {
        // Refuel for each process call
        let _ = self.store.set_fuel(self.limits.max_fuel);

        // Serialize input to JSON, write to WASM memory, call factor_process
        // For now, this is a stub that will be implemented when the full
        // WASM ABI (shared memory JSON exchange) is finalized.
        //
        // The flow will be:
        // 1. Serialize FactorInput to JSON bytes
        // 2. Allocate memory in WASM via exported alloc function
        // 3. Write JSON bytes to WASM memory
        // 4. Call factor_process(ptr, len) -> result_ptr
        // 5. Read Signal JSON from result memory
        // 6. Deserialize to AlphaSignal

        // Check warmup via exported function
        if let Ok(warmup_fn) = self
            .instance
            .get_typed_func::<(), i32>(&mut self.store, "factor_warmup_complete")
        {
            self.warmup = warmup_fn.call(&mut self.store, ()).unwrap_or(0) != 0;
        }

        None // Stub — WASM ABI for process() will be added in next iteration
    }

    fn warmup_complete(&self) -> bool {
        self.warmup
    }

    fn reset(&mut self) {
        if let Ok(reset_fn) = self
            .instance
            .get_typed_func::<(), ()>(&mut self.store, "factor_reset")
        {
            let _ = reset_fn.call(&mut self.store, ());
        }
        // Reinstantiate with fresh fuel
        let _ = self.store.set_fuel(self.limits.max_fuel);
    }
}
