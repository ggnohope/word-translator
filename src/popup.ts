import { listen } from "@tauri-apps/api/event";

type Sense = { pos: string; vi: string; note: string };
type Example = { en: string; vi: string; context: string };
type TranslationResult = {
  mode: "word" | "sentence";
  primary: string;
  senses: Sense[];
  examples: Example[];
};
type TranslateError = { kind: string; message?: string };

const content = document.getElementById("content") as HTMLDivElement;

function esc(s: string): string {
  const d = document.createElement("div");
  d.textContent = s;
  return d.innerHTML;
}

function renderLoading() {
  content.className = "state";
  content.textContent = "Đang dịch…";
}

function renderError(err: TranslateError) {
  content.className = "state error";
  const map: Record<string, string> = {
    NoApiKey: "Chưa có API key — mở Settings ở menu bar để nhập.",
    EmptySelection: "Chưa chọn text nào.",
    Refusal: "Yêu cầu bị từ chối.",
  };
  content.textContent = map[err.kind] ?? `Lỗi: ${err.message ?? err.kind}`;
}

function renderResult(r: TranslationResult) {
  content.className = "";
  const senses = r.senses
    .map(
      (s) =>
        `<div class="sense"><span class="pos">${esc(s.pos)}</span>${esc(s.vi)}${
          s.note ? ` — <span style="color:var(--muted)">${esc(s.note)}</span>` : ""
        }</div>`,
    )
    .join("");
  const examples = r.examples
    .map(
      (e) =>
        `<div class="example">${
          e.context ? `<span class="ctx">${esc(e.context)}</span> ` : ""
        }${esc(e.en)}<span class="vi">${esc(e.vi)}</span></div>`,
    )
    .join("");

  content.innerHTML = `
    <div class="head">
      <div class="primary">${esc(r.primary)}</div>
    </div>
    ${senses ? `<div class="section"><div class="label">Các nghĩa</div>${senses}</div>` : ""}
    ${examples ? `<div class="section scroll"><div class="label">Ví dụ</div>${examples}</div>` : ""}
  `;
}

await listen("translation-loading", renderLoading);
await listen<TranslationResult>("translation-result", (e) => renderResult(e.payload));
await listen<TranslateError>("translation-error", (e) => renderError(e.payload));

// Esc closes the popup.
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    import("@tauri-apps/api/webviewWindow").then(({ getCurrentWebviewWindow }) =>
      getCurrentWebviewWindow().hide(),
    );
  }
});
