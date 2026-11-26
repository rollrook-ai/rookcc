// Loads rookcc_wasm.wasm and exposes check(source), build(source) and outline(source), each returning the parsed report.
export class Rookcc {
  static ROOKCC_LENGTH_BYTES = 4;

  constructor(instance) {
    this.exports = instance.exports;
  }

  static async load(bytes) {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new Rookcc(instance);
  }

  check(source) {
    return this.call(this.exports.rookcc_check, source);
  }

  build(source) {
    return this.call(this.exports.rookcc_build, source);
  }

  outline(source) {
    return this.call(this.exports.rookcc_outline, source);
  }

  call(entry, source) {
    const input = new TextEncoder().encode(source);
    const pointer = this.exports.rookcc_alloc(input.length);
    new Uint8Array(this.exports.memory.buffer, pointer, input.length).set(input);
    const result = entry(pointer, input.length);
    this.exports.rookcc_dealloc(pointer, input.length);
    const view = new DataView(this.exports.memory.buffer);
    const length = view.getUint32(result, true);
    const bytes = new Uint8Array(this.exports.memory.buffer, result + Rookcc.ROOKCC_LENGTH_BYTES, length);
    const report = JSON.parse(new TextDecoder().decode(bytes));
    this.exports.rookcc_result_free(result);
    return report;
  }
}
