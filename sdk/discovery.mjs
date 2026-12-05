// SPDX-License-Identifier: GPL-3.0-or-later
// Development-only browser-compatible discovery contract; no transport or auth.
export const LIMITS = Object.freeze({ requestBytes: 16384, responseBytes: 1048576, entries: 64, scanned: 10000, depth: 16, pathBytes: 4096, queryBytes: 1024 });
const utf8 = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const errors = new Set(["invalid_request", "request_too_large", "unsupported_version", "denied", "unavailable"]);
const kinds = new Set(["file", "directory", "symlink", "other"]);
export class ProtocolError extends Error {
  constructor(code) { super(code); this.name = "ProtocolError"; this.code = code; }
}
function requireThat(condition, code) {
  if (!condition) throw new ProtocolError(code);
}
function shape(value, keys, code) {
  requireThat(value !== null && typeof value === "object" && !Array.isArray(value)
    && Object.keys(value).length === keys.length && keys.every(k => Object.hasOwn(value, k)), code);
}
function integer(n, min, max) {
  return Number.isSafeInteger(n) && n >= min && n <= max;
}
function hex(bytes) {
  return Array.from(bytes, b => b.toString(16).padStart(2, "0")).join("");
}
function pathParts(value, code) {
  requireThat(typeof value === "string" && value.length >= 2 && value.length <= LIMITS.pathBytes * 2
    && value.length % 2 === 0 && !/[^0-9a-f]/u.test(value), code);
  if (value === "2e") return [];
  const parts = [];
  let start = 0;
  for (let i = 0; i < value.length; i += 2) {
    const b = value.slice(i, i + 2);
    requireThat(b !== "00", code);
    if (b === "2f") {
      parts.push(value.slice(start, i));
      start = i + 2;
    }
  }
  parts.push(value.slice(start));
  requireThat(parts.every(p => p !== "" && p !== "2e" && p !== "2e2e"), code);
  return parts;
}
function bytesFromHex(value) {
  const raw = new Uint8Array(value.length / 2);
  for (let i = 0; i < raw.length; i++) raw[i] = Number.parseInt(value.slice(i * 2, i * 2 + 2), 16);
  return raw;
}
export function pathHex(raw) {
  requireThat(raw instanceof Uint8Array && raw.length <= LIMITS.pathBytes, "invalid_request");
  const result = hex(raw);
  pathParts(result, "invalid_request");
  return result;
}
function label(value) {
  return typeof value === "string" && value.length >= 1 && value.length <= 64 && !/[^A-Za-z0-9_-]/u.test(value);
}
function validQuery(query) {
  if (typeof query !== "string" || query.length === 0 || query.length > LIMITS.queryBytes || query.includes("\0")) return false;
  const raw = utf8.encode(query);
  return raw.length <= LIMITS.queryBytes && decoder.decode(raw) === query;
}
/** @typedef {{version:1, operation:"inspect",provider:string,grant:string,path_hex:string}} InspectRequest */
/** @typedef {{version:1,operation:"list",provider:string,grant:string,path_hex:string,include_hidden:boolean,entries:number,scanned:number,depth:0}} ListRequest */
/** @typedef {{version:1,operation:"search",provider:string,grant:string,path_hex:string,include_hidden:boolean,entries:number,scanned:number,depth:number,query:string}} SearchRequest */
/** @typedef {InspectRequest | ListRequest | SearchRequest} DiscoveryRequest */
/** Construct an immutable validated request, with no ambient host path or identity claim.
 * @param {DiscoveryRequest} request
 * @returns {Readonly<DiscoveryRequest>}
 */
export function buildRequest(request) {
  const code = "invalid_request";
  requireThat(request !== null && typeof request === "object" && !Array.isArray(request), code);
  const op = request.operation;
  requireThat(["inspect", "list", "search"].includes(op), code);
  const keys = ["version", "operation", "provider", "grant", "path_hex"];
  if (op !== "inspect") keys.push("include_hidden", "entries", "scanned", "depth");
  if (op === "search") keys.push("query");
  shape(request, keys, code);
  requireThat(request.version === 1 && label(request.provider) && label(request.grant), code);
  pathParts(request.path_hex, code);
  if (op !== "inspect") {
    requireThat(typeof request.include_hidden === "boolean" && integer(request.entries, 1, LIMITS.entries)
      && integer(request.scanned, 1, LIMITS.scanned) && integer(request.depth, 0, op === "list" ? 0 : LIMITS.depth), code);
  }
  if (op === "search") requireThat(validQuery(request.query), code);
  // Copy only known scalars: never serialize a caller-supplied toJSON method.
  const value = Object.fromEntries(keys.map(k => [k, request[k]]));
  requireThat(utf8.encode(JSON.stringify(value)).length <= LIMITS.requestBytes, code);
  return Object.freeze(value);
}
export function encodeRequest(request) {
  return utf8.encode(JSON.stringify(buildRequest(request)));
}
function displayComponent(component) {
  const raw = bytesFromHex(component);
  try {
    const value = decoder.decode(raw);
    return Array.from(value, c => {
      if (c === "\\") return "\\\\";
      // Escape controls, format (including bidi), line and paragraph separators.
      if (/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u.test(c)) return "\\u{" + c.codePointAt(0).toString(16) + "}";
      return c;
    }).join("");
  } catch {
    return Array.from(raw, b => b >= 32 && b <= 126 && b !== 92 ? String.fromCharCode(b) : "\\x" + b.toString(16).padStart(2, "0")).join("");
  }
}
/** Display only: use path_hex, never this label, as the identity or request path.
 * Render as plain text, not HTML, URLs, commands, or filesystem paths.
 */
export function displayPath(value) {
  const parts = pathParts(value, "invalid_response");
  return parts.length ? parts.map(displayComponent).join("/") : ".";
}
function asciiFold(b) { return b >= 65 && b <= 90 ? b + 32 : b; }
function matchesName(name, query) {
  const haystack = bytesFromHex(name);
  const needle = utf8.encode(query);
  for (let i = 0; i <= haystack.length - needle.length; i++) {
    if (needle.every((b, j) => asciiFold(b) === asciiFold(haystack[i + j]))) return true;
  }
  return false;
}
function entry(value, req, base) {
  const code = "invalid_response";
  shape(value, ["path_hex", "kind", "bytes"], code);
  const parts = pathParts(value.path_hex, code);
  requireThat(kinds.has(value.kind), code);
  if (value.kind === "file") {
    requireThat(typeof value.bytes === "string" && value.bytes.length >= 1 && value.bytes.length <= 20
      && !/[^0-9]/u.test(value.bytes) && (value.bytes === "0" || value.bytes[0] !== "0")
      && BigInt(value.bytes) <= 18446744073709551615n, code);
  } else requireThat(value.bytes === null, code);
  if (req.operation === "inspect") {
    requireThat(value.path_hex === req.path_hex, code);
    if (req.path_hex === "2e") requireThat(value.kind === "directory", code);
  } else {
    requireThat(parts.length > base.length && base.every((p, i) => p === parts[i]), code);
    const relative = parts.slice(base.length);
    requireThat(relative.length <= req.depth + 1, code);
    if (!req.include_hidden) requireThat(relative.every(p => !p.startsWith("2e")), code);
    if (req.operation === "search") requireThat(matchesName(relative[relative.length - 1], req.query), code);
  }
  return Object.freeze({ path_hex: value.path_hex, kind: value.kind, bytes: value.bytes, display_path: displayPath(value.path_hex) });
}
/** Parse a bounded, compact v1 response and validate against the exact originating request.
 * The response must be the gateway's compact JSON serialization (no whitespace, duplicate
 * keys or alternate escape spellings). This is not an authentication or integrity check.
 * @param {Uint8Array} raw
 * @param {DiscoveryRequest} request
 */
export function decodeResponse(raw, request) {
  const req = buildRequest(request);
  const code = "invalid_response";
  requireThat(raw instanceof Uint8Array && raw.length > 0 && raw.length <= LIMITS.responseBytes, code);
  let value, source;
  try { source = decoder.decode(raw); value = JSON.parse(source); } catch { throw new ProtocolError(code); }
  requireThat(value !== null && typeof value === "object" && !Array.isArray(value) && value.version === 1, code);
  let result;
  if (value.status === "error") {
    shape(value, ["version", "status", "code"], code);
    requireThat(errors.has(value.code), code);
    result = Object.freeze({ version: 1, status: "error", code: value.code });
  } else {
    requireThat(value.status === "ok", code);
    const base = pathParts(req.path_hex, code);
    if (req.operation === "inspect") {
      shape(value, ["version", "status", "entry"], code);
      result = Object.freeze({ version: 1, status: "ok", entry: entry(value.entry, req, base) });
    } else {
      shape(value, ["version", "status", "entries", "scanned", "skipped_errors", "truncated", "incomplete"], code);
      requireThat(Array.isArray(value.entries) && value.entries.length <= req.entries
        && integer(value.scanned, value.entries.length, req.scanned)
        && integer(value.skipped_errors, 0, 2 * value.scanned + 1)
        && typeof value.truncated === "boolean" && typeof value.incomplete === "boolean"
        && value.incomplete === (value.truncated || value.skipped_errors !== 0), code);
      const entries = value.entries.map(e => entry(e, req, base));
      requireThat(new Set(entries.map(e => e.path_hex)).size === entries.length, code);
      result = Object.freeze({ version: 1, status: "ok", entries: Object.freeze(entries), scanned: value.scanned,
        skipped_errors: value.skipped_errors, truncated: value.truncated, incomplete: value.incomplete });
    }
  }
  // JSON.parse alone silently overwrites duplicate keys. After validating every
  // value/shape, compare against compact serialization of the parsed flat/limited
  // object. All wire strings are restricted ASCII, numbers small integers.
  // Reject aliases, duplicate keys, whitespace and alternate number spelling.
  requireThat(JSON.stringify(value) === source, code);
  return result;
}
