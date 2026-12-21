/* tslint:disable */
/* eslint-disable */

export class WasmOfdDocument {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    attachmentsJson(): string;
    bookmarksJson(): string;
    docInfoJson(): string;
    encryptionJson(): string;
    exportPdf(dpi: number, show_templates: boolean, show_background: boolean, show_body: boolean, show_foreground: boolean, show_annotations: boolean, show_stamps: boolean): Uint8Array;
    fileName(): string;
    missingGlyphsJson(page_index: number): string;
    /**
     * Open an encrypted OFD archive using a password (and optional username).
     */
    static openWithPassword(bytes: Uint8Array | number[], file_name: string, password: string, user_name?: string | null): WasmOfdDocument;
    /**
     * Open an unencrypted OFD archive from raw bytes.
     * Throws `"ENCRYPTED"` if the package declares encryption.
     */
    static open(bytes: Uint8Array | number[], file_name: string): WasmOfdDocument;
    outlinesJson(): string;
    pageCount(): number;
    /**
     * Returns `[widthMm, heightMm]` for the given 0-based page index.
     */
    pageSizeMm(page_index: number): Array<any>;
    readAttachment(index: number): Uint8Array;
    refreshFallbackFonts(): void;
    renderPagePng(page_index: number, dpi: number, show_templates: boolean, show_background: boolean, show_body: boolean, show_foreground: boolean, show_annotations: boolean, show_stamps: boolean): Uint8Array;
    /**
     * Render a page to straight RGBA8 bytes. Returns an object `{ width, height, data }`.
     */
    renderPageRgba(page_index: number, dpi: number, show_templates: boolean, show_background: boolean, show_body: boolean, show_foreground: boolean, show_annotations: boolean, show_stamps: boolean): any;
    /**
     * Return raw seal image bytes (or rendered PNG bytes when the seal is an embedded OFD vector seal).
     */
    sealPreviewPng(sig_index: number): Uint8Array | undefined;
    searchTextJson(query: string): string;
    signaturesJson(): string;
    warningsJson(): string;
}

/**
 * Register a TTF/OTF/TTC fallback font buffer for rendering OFD documents
 * that do not embed their own fonts (e.g. Source Han Serif/Sans SC).
 */
export function registerFallbackFont(bytes: Uint8Array | number[]): boolean;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_wasmofddocument_free: (a: number, b: number) => void;
    readonly registerFallbackFont: (a: number, b: number) => number;
    readonly wasmofddocument_attachmentsJson: (a: number, b: number) => void;
    readonly wasmofddocument_bookmarksJson: (a: number, b: number) => void;
    readonly wasmofddocument_docInfoJson: (a: number, b: number) => void;
    readonly wasmofddocument_encryptionJson: (a: number, b: number) => void;
    readonly wasmofddocument_exportPdf: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly wasmofddocument_fileName: (a: number, b: number) => void;
    readonly wasmofddocument_missingGlyphsJson: (a: number, b: number, c: number) => void;
    readonly wasmofddocument_open: (a: number, b: number, c: number, d: number, e: number) => void;
    readonly wasmofddocument_openWithPassword: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly wasmofddocument_outlinesJson: (a: number, b: number) => void;
    readonly wasmofddocument_pageCount: (a: number) => number;
    readonly wasmofddocument_pageSizeMm: (a: number, b: number, c: number) => void;
    readonly wasmofddocument_readAttachment: (a: number, b: number, c: number) => void;
    readonly wasmofddocument_refreshFallbackFonts: (a: number) => void;
    readonly wasmofddocument_renderPagePng: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => void;
    readonly wasmofddocument_renderPageRgba: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => void;
    readonly wasmofddocument_sealPreviewPng: (a: number, b: number) => any;
    readonly wasmofddocument_searchTextJson: (a: number, b: number, c: number, d: number) => void;
    readonly wasmofddocument_signaturesJson: (a: number, b: number) => void;
    readonly wasmofddocument_warningsJson: (a: number, b: number) => void;
    readonly __wbindgen_export: (a: number) => void;
    readonly __wbindgen_export2: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_export3: (a: number, b: number) => number;
    readonly __wbindgen_export4: (a: number, b: number, c: number) => void;
    readonly __wbindgen_add_to_stack_pointer: (a: number) => number;
    readonly __wbindgen_export5: (a: number) => void;
    readonly __wbindgen_export6: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
