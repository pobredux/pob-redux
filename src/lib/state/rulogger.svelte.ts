import { writeTextFile, readTextFile, appPaths } from "$lib/engine.svelte";

/**
 * RULogger-эквивалент: логирует строки, для которых `translate_for_render` не
 * нашёл перевода (ключ отсутствует в `messages/pob/ru.json`), в локальный файл
 * с дедупликацией — аналог `untranslated_live.log` из форков PoB1Fork / PoB2Fork.
 *
 * Дедупликация ведётся в памяти (Set), поэтому каждая строка записывается в файл
 * не более одного раза за сессию. Запись в файл асинхронна и не блокирует рендер
 * UI.
 */

const logged = new Set<string>();
let logPath: string | null = null;

async function ensureLogPath(): Promise<string> {
  if (logPath) return logPath;
  const paths = await appPaths();
  logPath = `${paths.user_dir.replace(/\\$/, "")}/logs/untranslated_live.log`;
  return logPath;
}

/**
 * Записывает `text` в лог непереведённых строк, если его там ещё нет.
 * Безопасно вызывать многократно для одной и той же строки — дедупликация
 * срабатывает и в памяти, и на уровне файла.
 */
export async function logUntranslated(text: string): Promise<void> {
  if (!text || text.trim() === "") return;
  if (logged.has(text)) return;
  logged.add(text);

  // Запись лога не должна валить приложение: если путь недоступен (например,
  // вне builds_dir, куда write_text_file confinement не пускает), просто
  // пропускаем запись. Дедупликация в памяти уже сработала, поэтому повторных
  // попыток для той же строки не будет.
  try {
    const path = await ensureLogPath();
    let existing = "";
    try {
      existing = await readTextFile(path);
    } catch {
      /* файл ещё не существует — создадим */
    }
    const lines = existing ? existing.split("\n") : [];
    if (lines.includes(text)) {
      return;
    }
    lines.push(text);
    await writeTextFile(path, lines.join("\n"));
  } catch {
    /* логирование недоступно — продолжаем без записи */
  }
}
