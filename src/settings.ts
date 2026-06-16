import { invoke } from "@tauri-apps/api/core";

type ConfigDto = { hotkey: string; model: string; theme: string; has_api_key: boolean };

const apiKey = document.getElementById("apiKey") as HTMLInputElement;
const model = document.getElementById("model") as HTMLSelectElement;
const theme = document.getElementById("theme") as HTMLSelectElement;
const status = document.getElementById("status") as HTMLDivElement;
const save = document.getElementById("save") as HTMLButtonElement;

const cfg = await invoke<ConfigDto>("get_config");
model.value = cfg.model;
theme.value = cfg.theme;
apiKey.placeholder = cfg.has_api_key ? "•••••• (đã lưu — để trống nếu giữ nguyên)" : "sk-ant-…";

save.addEventListener("click", async () => {
  status.textContent = "Đang lưu…";
  try {
    await invoke("save_settings", {
      model: model.value,
      theme: theme.value,
      apiKey: apiKey.value.trim() === "" ? null : apiKey.value.trim(),
    });
    apiKey.value = "";
    status.textContent = "Đã lưu. Khởi động lại app nếu bạn đổi hotkey.";
  } catch (e) {
    status.textContent = `Lỗi: ${String(e)}`;
  }
});
