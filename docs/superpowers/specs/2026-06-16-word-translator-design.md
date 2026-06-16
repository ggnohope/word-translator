# Word Translator — Design Spec

**Date:** 2026-06-16
**Status:** Approved (brainstorming complete)
**Platform:** macOS

## Mục tiêu (Goal)

Một app desktop chạy trên macOS: khi người dùng bôi đen một từ hoặc một câu tiếng Anh ở
bất kỳ ứng dụng nào và nhấn global hotkey, một popup hiện ra tại vị trí con trỏ, dịch sang
tiếng Việt kèm các nghĩa khác nhau và ví dụ trong nhiều ngữ cảnh.

## Quyết định đã chốt (Decisions)

| Vấn đề | Lựa chọn |
|--------|----------|
| Trigger | Global hotkey (mặc định `⌥+D`), hoạt động ở mọi app |
| Translation engine | Claude API (LLM), có cache local |
| Nội dung popup | Bản dịch chính + nhiều nghĩa/sắc thái + ví dụ đa ngữ cảnh |
| Layout | Layout A — thẻ dọc cuộn được, dark mode (có tùy chọn theo system theme) |
| Tech stack | Tauri (Rust backend + web UI) |
| Word vs sentence | Tự động phân biệt theo độ dài selection |

> Bỏ khỏi scope v1 (YAGNI): phiên âm IPA, text-to-speech, đồng bộ cloud, đa nền tảng
> (Windows/Linux). Có thể thêm sau.

## 1. Kiến trúc (Architecture)

App Tauri chạy nền dưới dạng **menu bar app** (ẩn khỏi Dock), gồm 3 phần:

- **Rust backend (core)** — đăng ký global hotkey, capture selection, gọi Claude API,
  quản lý cache (SQLite) và config.
- **Web frontend (popup)** — cửa sổ borderless, always-on-top, transparent; render kết quả
  theo Layout A; tự đóng khi click ra ngoài hoặc nhấn `Esc`.
- **Menu bar icon** — mở Settings (hotkey, API key, model, theme), bật/tắt, thoát.

Mỗi unit có một trách nhiệm rõ ràng và giao tiếp qua interface định nghĩa sẵn:
- `selection_capture` — đọc text đang bôi đen, trả về `String`.
- `translator` — nhận `(text, mode)`, trả về `TranslationResult` (qua cache hoặc Claude).
- `cache` — get/put theo cache key.
- `claude_client` — gọi API, parse structured output (có thể mock khi test).
- popup frontend — nhận `TranslationResult` và render.

## 2. Luồng dữ liệu (Data flow)

```
Bôi đen text → nhấn hotkey (⌥+D)
  → Rust: lưu clipboard hiện tại → gửi Cmd+C → đọc clipboard mới → KHÔI PHỤC clipboard cũ
  → Phát hiện mode: 1–3 từ = "word mode"; dài hơn = "sentence mode"
  → Check cache (SQLite). Hit → render ngay. Miss → gọi Claude API
  → Claude trả JSON có cấu trúc → lưu cache → render popup tại vị trí con trỏ
```

**Lưu ý kỹ thuật:** Đọc selection xuyên app trên macOS dùng cách **giả lập Cmd+C** rồi đọc
clipboard (đáng tin cậy hơn Accessibility API cho text selection). Bắt buộc khôi phục
clipboard gốc của user sau khi đọc. App cần quyền **Accessibility** để gửi keystroke — có
onboarding hướng dẫn cấp quyền lần đầu.

## 3. Tích hợp Claude API

- **Model mặc định:** `claude-haiku-4-5` (nhanh, rẻ, phù hợp text ngắn, mục tiêu < 2s).
  Cho đổi sang Sonnet/Opus trong Settings.
- **Structured output** qua tool use / JSON schema, đảm bảo đúng cấu trúc:

```json
{
  "mode": "word | sentence",
  "primary": "bản dịch chính (sát ngữ cảnh)",
  "senses": [
    { "pos": "n.", "vi": "địa chỉ", "note": "nơi cư trú / email" }
  ],
  "examples": [
    { "en": "We must address this issue.", "vi": "Ta phải giải quyết vấn đề này.", "context": "công việc" }
  ]
}
```

- **Streaming** bật để popup hiện kết quả dần, giảm cảm giác chờ.
- **Hai system prompt riêng:** word-mode (ưu tiên senses + examples) và sentence-mode
  (ưu tiên dịch nguyên văn tự nhiên + highlight vài cụm khó kèm nghĩa).

## 4. Cache local (SQLite)

Bảng:

```sql
translations(
  text_hash   TEXT PRIMARY KEY,   -- hash(source_text + mode + model)
  source_text TEXT,
  mode        TEXT,
  result_json TEXT,
  created_at  INTEGER,
  hit_count   INTEGER DEFAULT 0
)
```

- Cache hit → trả tức thì, 0 token; tăng `hit_count`.
- Cache miss → gọi API, lưu kết quả.
- Là nền tảng cho tính năng tương lai: ôn lại từ đã tra, thống kê từ tra nhiều lần.

## 5. Cấu hình & bảo mật (Config & security)

- **API key** lưu trong **macOS Keychain** (không lưu plaintext).
- Config khác (hotkey, model, theme `light|dark|system`) lưu file JSON trong app data dir.
- **Settings window** tối giản: nhập API key, đổi hotkey, chọn model, chọn theme.

## 6. Xử lý lỗi (Error handling)

| Tình huống | Hành vi |
|------------|---------|
| Chưa có API key | Popup nhắc mở Settings |
| Mất mạng / API lỗi | Thông báo lỗi gọn + nút "Thử lại", không crash |
| Clipboard rỗng (không chọn gì) | Popup nhỏ "Chưa chọn text nào" |
| Chưa cấp quyền Accessibility | Onboarding hướng dẫn mở System Settings |
| Rate limit / timeout | Thông báo rõ; clipboard gốc của user luôn được giữ nguyên |

## 7. Testing

- **Rust unit tests:** logic phát hiện word/sentence, tạo cache key, parse JSON response,
  khôi phục clipboard.
- **Mock Claude client:** test luồng cache hit/miss và error handling, không tốn token thật.
- **Frontend tests:** render popup với các response mẫu (nhiều nghĩa, 1 nghĩa, câu dài, lỗi).
- **Manual smoke test:** checklist thử hotkey + popup trên browser, Notes, PDF reader.

## Mở rộng tương lai (Out of scope, ghi nhận)

- Phiên âm IPA + phát âm (TTS).
- Lịch sử / ôn tập từ vựng dựa trên cache.
- Hỗ trợ Windows/Linux (Tauri vốn cross-platform).
- Dịch ngược Việt → Anh.
