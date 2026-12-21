import * as pdfjs from "pdfjs-dist/legacy/build/pdf.mjs";
import pdfWorkerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";

// The legacy build carries the polyfills needed by older Android WebViews
// (Chromium < 140 lacks Uint8Array#toHex, which PDF.js 6 uses for fingerprints).
export const PDF_BASE_SCALE = 1.35;
pdfjs.GlobalWorkerOptions.workerSrc = pdfWorkerUrl;

export { pdfjs };
