/**
 * Entry point of the document renderer that runs inside the web view (bundled to assets/document/renderer.js by
 * tools/build-document-renderer.mjs). It lays out the resume with the chosen template, paginates it and reports the
 * result to the host through `window.__document`.
 */
import type { DocumentModel } from "../model";
import { pagePx } from "../page";
import type { Rr4Name } from "../templates/reactive-resume";
import { renderRr4Page } from "../templates/reactive-resume";
import type { Slice } from "./paginate";
import { paginate } from "./paginate";
import { DEEDY_BOTTOM, renderDeedyPage } from "../templates/ports/deedy";
import { JAKE_BOTTOM, renderJakePage } from "../templates/ports/jake";
import { ahBottomPx, renderAwesomePage } from "../templates/awesome/engine";
import { renderRendercvPage } from "../templates/ports/rendercv";
import { rendercvBottomPx } from "../templates/ports/rendercv.css";
import type { R26Name } from "../templates/originals/r26";
import { r26BottomPx, renderR26Page } from "../templates/originals/r26";

export type RenderRequest = { template: string; model: DocumentModel; fit?: boolean };
export type RenderReport = { ok: true; pages: number; overflow: string[]; ms: number; scale: number } | { ok: false; error: string };

declare global {
	interface Window {
		__document?: RenderReport;
	}
}

function render(family: string, name: string, model: DocumentModel, slice: Slice, opts: { isFirstPage: boolean; pageIndex: number }): string {
	if (family === "rr4") return renderRr4Page(name as Rr4Name, model, slice, opts);
	if (family === "port" && name === "jake") return renderJakePage(model, slice, opts);
	if (family === "port" && name === "deedy") return renderDeedyPage(model, slice, opts);
	if (family === "rendercv") return renderRendercvPage(name, model, slice, opts);
	if (family === "ah") return renderAwesomePage(name, model, slice, opts);
	if (family === "r26") return renderR26Page(name as R26Name, model, slice, opts);
	throw new Error(`Unknown template: ${family}:${name}`);
}

function bottomMargin(family: string, name: string, model: DocumentModel): number {
	if (family === "port" && name === "jake") return JAKE_BOTTOM;
	if (family === "port" && name === "deedy") return DEEDY_BOTTOM;
	if (family === "rendercv") return rendercvBottomPx(name);
	if (family === "ah") return ahBottomPx(name);
	if (family === "r26") return r26BottomPx(model);
	return model.metadata.margin;
}

/** Resolves once every <img> in `root` has loaded and decoded (or failed); at most `limitMs`. */
/**
 * An email address or phone number split over two lines can't be read by ATS parsers ("name@example.c" / "om"),
 * which narrow sidebars cause at normal text sizes. Such a line is kept on one line and its text made smaller until
 * it fits its column (down to 70 %); it only ever gets smaller, so the page never grows.
 */
function keepContactsOnOneLine(root: HTMLElement): void {
	for (const link of Array.from(root.querySelectorAll<HTMLElement>('a[href^="mailto:"], a[href^="tel:"]'))) {
		const lineHeight = Number.parseFloat(getComputedStyle(link).lineHeight) || Number.parseFloat(getComputedStyle(link).fontSize) * 1.4;
		if (link.getBoundingClientRect().height <= lineHeight * 1.5) continue;
		// The column it sits in, measured before anything changes: the line must fit inside it, and the column must not
		// grow (a flex row would otherwise widen to the unwrapped text and squeeze its neighbours).
		const column = (link.closest("section, aside, header, .doc-page") as HTMLElement | null) ?? root;
		const before = column.getBoundingClientRect();
		const base = Number.parseFloat(getComputedStyle(link).fontSize);
		const fits = () => {
			const r = link.getBoundingClientRect();
			const c = column.getBoundingClientRect();
			return r.height <= lineHeight * 1.5 && r.right <= before.right + 0.5 && r.left >= before.left - 0.5 && Math.abs(c.width - before.width) < 0.5;
		};
		link.style.whiteSpace = "nowrap";
		let scale = 1;
		while (!fits() && scale > 0.7) {
			scale -= 0.05;
			link.style.fontSize = `${(base * scale).toFixed(2)}px`;
		}
		// Too long even at 70 %: leave it wrapping as the design draws it.
		if (!fits()) {
			link.style.whiteSpace = "";
			link.style.fontSize = "";
		}
	}
}

/** True when an item or unsplit section on some page ends below that page's bottom margin. */
function runsPastBottom(pages: HTMLElement[], page: { height: number; bottom: number }): boolean {
	return pages.some((frame) => {
		const limit = frame.getBoundingClientRect().top + page.height - page.bottom + 0.5;
		return Array.from(frame.querySelectorAll<HTMLElement>("[data-k], section[id]")).some((el) => el.getBoundingClientRect().bottom > limit && el.getBoundingClientRect().height < page.height);
	});
}

function imagesReady(root: HTMLElement, limitMs = 3000): Promise<void> {
	const waits = Array.from(root.querySelectorAll("img")).map((img) =>
		(img.complete ? Promise.resolve() : new Promise<void>((done) => {
			img.addEventListener("load", () => done(), { once: true });
			img.addEventListener("error", () => done(), { once: true });
		})).then(() => (img.naturalWidth > 0 && img.decode ? img.decode().catch(() => undefined) : undefined)),
	);
	if (!waits.length) return Promise.resolve();
	return Promise.race([Promise.all(waits).then(() => undefined), new Promise<void>((done) => setTimeout(done, limitMs))]);
}

export async function run(request: RenderRequest): Promise<RenderReport> {
	const t0 = performance.now();
	try {
		// "name.2" is version 2 of a document: the same engine and layout (its CSS differs, see catalog.ts).
		const [family, versioned] = request.template.split(":") as [string, string];
		const name = versioned.replace(/\.\d+$/, "");
		const model = request.model;
		const root = document.documentElement.style;
		// The resume's text size is in points (Style: Small 9.5, Standard 10, Large 11). Reactive Resume sizes its text in
		// CSS px from the root size, and the PDF prints 1 CSS px as 0.75 pt, so the size is converted: 10 pt is 13.33 px.
		// (Until 0.4.2 it was applied as px, so those designs printed body text at 7.5 pt.)
		const textPx = family === "rr4" || family === "r26" ? (model.metadata.font.size * 4) / 3 : model.metadata.font.size;
		root.setProperty("font-size", `${textPx}px`);
		root.setProperty("line-height", `${model.metadata.lineHeight}`);
		root.setProperty("--margin", `${model.metadata.margin}px`);
		root.setProperty("--font-size", `${textPx}px`);
		root.setProperty("--line-height", `${model.metadata.lineHeight}`);
		root.setProperty("--color-foreground", model.metadata.theme.text);
		root.setProperty("--color-primary", model.metadata.theme.primary);
		root.setProperty("--color-background", model.metadata.theme.background);
		root.setProperty("--doc-font", `"${model.metadata.font.family}"`);
		// Load every declared face before measuring. `fonts.ready` alone resolves at once here (no text uses the
		// fonts yet), and Android's WebView then measures the first page with fallback metrics, so the printed page
		// came out taller than measured (last lines cut off). WebKit happened to decode them in time.
		const faces: Promise<unknown>[] = [];
		document.fonts.forEach((face) => faces.push(face.load().catch(() => undefined)));
		await Promise.all(faces);
		await document.fonts.ready;
		const base = pagePx(model.metadata.format);
		const photo = (model.basics as { picture?: { url?: string } }).picture?.url;
		if (photo) {
			const img = new Image();
			img.src = photo;
			(window as unknown as { __photo?: HTMLImageElement }).__photo = img;
			await Promise.race([img.decode().catch(() => undefined), new Promise((done) => setTimeout(done, 3000))]);
		}
		const slice: Slice = model.columns.map((col) => col.map((id) => ({ section: id, items: id === "summary" ? null : (model.sections[id]?.items ?? []).filter((i) => i.visible).map((i) => i.id) })));
		const container = document.getElementById("document")!;
		// Fit to one page: lay the resume out on a slightly larger virtual page, then zoom the result down to the real
		// page size, so text, spacing and margins all shrink together and nothing is cut.
		const SCALES = request.fit ? [1, 0.96, 0.92, 0.88, 0.85, 0.82, 0.79, 0.76] : [1];
		let scale = 1;
		let geometry = { width: base.width, height: base.height, bottom: bottomMargin(family, name, model) };
		const layOut = () => {
			container.style.zoom = "";
			container.replaceChildren();
			const result = paginate(container, slice, (s, o) => render(family, name, model, s, o), geometry);
			result.pages.forEach((p, i) => p.setAttribute("data-page", String(i + 1)));
			for (const el of Array.from(container.querySelectorAll<HTMLElement>('[data-doc="page-total"]'))) el.textContent = String(result.pages.length);
			return result;
		};
		let pages: HTMLElement[] = [];
		let overflow: string[] = [];
		for (const s of SCALES) {
			scale = s;
			geometry = { width: base.width / s, height: base.height / s, bottom: bottomMargin(family, name, model) };
			({ pages, overflow } = layOut());
			keepContactsOnOneLine(container);
			if (pages.length <= 1) break;
		}
		await document.fonts.ready;
		await imagesReady(container);
		if (runsPastBottom(pages, geometry)) {
			({ pages, overflow } = layOut());
			keepContactsOnOneLine(container);
			await imagesReady(container);
		}
		if (scale !== 1) container.style.zoom = String(scale);
		const report: RenderReport = { ok: true, pages: pages.length, overflow, ms: Math.round(performance.now() - t0), scale };
		window.__document = report;
		try { parent.postMessage({ caResume: report }, "*"); } catch {}
		return report;
	} catch (e) {
		const report: RenderReport = { ok: false, error: (e as Error).message };
		window.__document = report;
		return report;
	}
}
