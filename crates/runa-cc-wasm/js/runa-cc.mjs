// Loads runa_cc_wasm.wasm and exposes check(source), build(source) and outline(source), and
// check_cookbook(cookbook), build_cookbook(cookbook) and outline_cookbook(cookbook) for a cookbook
// given as {files, dependencies} or its JSON text, each returning the parsed report.
export class RunaCc {
  static RUNA_CC_LENGTH_BYTES = 4;

  constructor(instance) {
    this.exports = instance.exports;
  }

  static async load(bytes) {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new RunaCc(instance);
  }

  check(source) {
    return this.call(this.exports.runa_cc_check, source);
  }

  build(source) {
    return this.call(this.exports.runa_cc_build, source);
  }

  outline(source) {
    return this.call(this.exports.runa_cc_outline, source);
  }

  check_cookbook(cookbook) {
    return this.call(this.exports.runa_cc_check_cookbook, RunaCc.cookbook_text(cookbook));
  }

  build_cookbook(cookbook) {
    return this.call(this.exports.runa_cc_build_cookbook, RunaCc.cookbook_text(cookbook));
  }

  outline_cookbook(cookbook) {
    return this.call(this.exports.runa_cc_outline_cookbook, RunaCc.cookbook_text(cookbook));
  }

  static cookbook_text(cookbook) {
    return typeof cookbook === "string" ? cookbook : JSON.stringify(cookbook);
  }

  call(entry, source) {
    const input = new TextEncoder().encode(source);
    const pointer = this.exports.runa_cc_alloc(input.length);
    new Uint8Array(this.exports.memory.buffer, pointer, input.length).set(input);
    const result = entry(pointer, input.length);
    this.exports.runa_cc_dealloc(pointer, input.length);
    const view = new DataView(this.exports.memory.buffer);
    const length = view.getUint32(result, true);
    const bytes = new Uint8Array(this.exports.memory.buffer, result + RunaCc.RUNA_CC_LENGTH_BYTES, length);
    const report = JSON.parse(new TextDecoder().decode(bytes));
    this.exports.runa_cc_result_free(result);
    return report;
  }
}
