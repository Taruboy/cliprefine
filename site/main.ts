import type { DiffSegment } from "../src/types/ipc";
import samples from "./demo-data.json";
import type { PopupDemo, SampleName } from "./popup";

interface Scene {
  /** The program behind the popup. */
  title: string;
  before: string;
  after?: string;
  isCode?: boolean;
  /** What was copied, the newest one first. */
  names: SampleName[];
  play(stage: Stage): Promise<void>;
}

const HISTORY: SampleName[] = ["url", "address", "pdf", "json", "color", "time", "secret", "spaces"];
/** The sample that a scene is about was copied last. */
const newest = (name: SampleName) => [name, ...HISTORY.filter((other) => other !== name)];

const SCENES: Record<string, Scene> = {
  url: {
    title: "새 메일",
    before: "말씀하신 키보드는 여기에서 볼 수 있어요.\n",
    names: newest("url"),
    async play(stage) {
      await stage.open();
      await stage.wait(2600);
      await stage.press("Shift+Enter");
      await stage.wait(3600);
    },
  },
  pdf: {
    title: "회의 안내",
    before: "안녕하세요, 이번 주 회의 안내예요.\n\n",
    names: newest("pdf"),
    async play(stage) {
      await stage.open(0);
      await stage.wait(700);
      stage.step(1);
      await stage.wait(2600);
      await stage.press("Shift+Enter", 2);
      await stage.wait(3600);
    },
  },
  color: {
    title: "style.css",
    before: ".button {\n  color: white;\n  background: ",
    after: ";\n}",
    isCode: true,
    names: newest("color"),
    async play(stage) {
      await stage.open();
      await stage.wait(1300);
      await stage.press("Tab", 0);
      await stage.wait(1300);
      await stage.press("ArrowDown", 1);
      await stage.wait(1300);
      await stage.press("Enter", 2);
      await stage.wait(3200);
    },
  },
  search: {
    title: "메신저",
    before: "회의실은 어디에서 예약해요?\n\n",
    names: HISTORY,
    async play(stage) {
      await stage.open(0);
      await stage.wait(1200);
      stage.step(1);
      for (const query of ["예", "예약"]) {
        stage.type(query);
        await stage.wait(450);
      }
      await stage.wait(1500);
      await stage.press("Enter", 2);
      await stage.wait(3200);
    },
  },
  secret: {
    title: "작업 기록",
    before: "스테이징 서버에 접속해서 확인하기\n",
    names: newest("secret"),
    async play(stage) {
      await stage.open(0);
      await stage.wait(2400);
      await stage.press("Ctrl+R", 1);
      await stage.wait(2400);
      await stage.press("Ctrl+R", 2);
      await stage.wait(2400);
    },
  },
};

const KEY_NAMES: Record<string, string> = { ArrowDown: "↓" };
const stages: Stage[] = [];
// Someone who prefers less motion starts the demos when they want to. One choice is for all of them.
let isPaused = matchMedia("(prefers-reduced-motion: reduce)").matches;

function element(tag: string, className: string, text = "") {
  const made = document.createElement(tag);
  made.className = className;
  made.textContent = text;
  return made;
}

class Stopped extends Error {}

/** One demo: a window to paste into, the app's popup over it, and the keys that are pressed. */
class Stage {
  private popup: PopupDemo | undefined;
  private readonly canvas = element("div", "canvas");
  private readonly pasted = element("span", "pasted");
  private readonly keys = element("p", "keys");
  private readonly toggle = element("button", "toggle") as HTMLButtonElement;
  private readonly frame = document.createElement("iframe");
  private readonly steps: Element[];
  private isVisible = false;
  private run = 0;

  constructor(
    private readonly root: HTMLElement,
    private readonly scene: Scene,
  ) {
    this.steps = [...(root.closest(".feature")?.querySelectorAll(".steps li") ?? [])];
    const editor = element("div", scene.isCode ? "editor code" : "editor");
    const page = element("p", "page", scene.before);
    page.append(this.pasted, element("span", "caret"), scene.after ?? "");
    editor.append(element("p", "title", scene.title), page);
    this.frame.title = "ClipRefine 팝업";
    this.frame.inert = true;
    this.canvas.setAttribute("aria-hidden", "true");
    this.canvas.append(editor, this.frame, this.keys);
    this.toggle.type = "button";
    this.toggle.addEventListener("click", () => {
      isPaused = !isPaused;
      for (const stage of stages) stage.update();
    });
    root.append(this.canvas, this.toggle);

    this.frame.addEventListener("popup-ready", () => {
      this.popup = this.frame.contentWindow?.popupDemo;
      // The picture that stands still until the demo runs.
      this.popup?.open(scene.names);
      this.show("Alt+V");
      this.canvas.classList.add("is-open");
      this.update();
    });
    this.frame.addEventListener("popup-paste", (event) => {
      this.pasted.textContent = (event as CustomEvent<string>).detail;
      this.canvas.classList.remove("is-open");
      this.canvas.classList.add("has-pasted");
    });
    new ResizeObserver(() => {
      const scale = root.clientWidth / this.canvas.offsetWidth;
      root.style.setProperty("--scale", String(scale));
    }).observe(root);
    // Loads shortly before it is needed.
    new IntersectionObserver(
      ([entry], observer) => {
        if (!entry?.isIntersecting) return;
        this.frame.src = new URL("popup.html", document.baseURI).href;
        observer.disconnect();
      },
      { rootMargin: "600px" },
    ).observe(root);
    new IntersectionObserver(
      ([entry]) => {
        this.isVisible = entry?.isIntersecting ?? false;
        this.update();
      },
      { threshold: 0.4 },
    ).observe(root);
    this.update();
  }

  /** Starts over whenever the demo comes into view, and stops when it leaves. */
  update() {
    this.toggle.classList.toggle("is-paused", isPaused);
    this.toggle.textContent = isPaused ? "재생" : "멈춤";
    this.toggle.setAttribute("aria-label", `${this.root.getAttribute("aria-label")} ${this.toggle.textContent}`);
    this.run += 1;
    if (this.popup && this.isVisible && !isPaused) this.loop(this.run);
  }

  private async loop(run: number) {
    try {
      while (run === this.run) {
        this.clear();
        await this.wait(900);
        await this.scene.play(this);
      }
    } catch (e) {
      if (!(e instanceof Stopped)) throw e;
    }
  }

  private clear() {
    this.canvas.classList.remove("is-open", "has-pasted");
    this.pasted.textContent = "";
    this.keys.replaceChildren();
    this.step(-1);
  }

  async wait(milliseconds: number) {
    const { run } = this;
    await new Promise((done) => setTimeout(done, milliseconds));
    if (run !== this.run) throw new Stopped();
  }

  step(index: number) {
    this.steps.forEach((step, at) => step.classList.toggle("is-now", at === index));
  }

  private show(keys: string) {
    this.keys.replaceChildren(...keys.split("+").map((key) => element("kbd", "", KEY_NAMES[key] ?? key)));
  }

  async open(step?: number) {
    if (step !== undefined) this.step(step);
    this.show("Alt+V");
    this.popup?.open(this.scene.names);
    await this.wait(250);
    this.canvas.classList.add("is-open");
  }

  type(query: string) {
    this.show([...query].join("+"));
    this.popup?.type(query);
  }

  async press(keys: string, step?: number) {
    if (step !== undefined) this.step(step);
    this.show(keys);
    await this.wait(350);
    this.popup?.press(keys);
  }
}

for (const root of document.querySelectorAll<HTMLElement>(".stage")) {
  const scene = SCENES[root.dataset.scene ?? ""];
  if (scene) stages.push(new Stage(root, scene));
}

function showChanges(list: HTMLElement) {
  const rows: [SampleName, string][] = [
    ["url", "추적 정보가 붙은 링크"],
    ["json", "한 줄로 된 JSON"],
    ["color", "색상 코드"],
    ["time", "숫자로 된 시각"],
    ["spaces", "빈 줄이 많은 글"],
  ];
  for (const [name, label] of rows) {
    const { preview } = samples[name];
    const before = element("dd", "before");
    const after = element("dd", "after", preview.default_refined_text ?? "");
    for (const { kind, text } of preview.diff_segments as DiffSegment[]) {
      if (kind === "insert") continue;
      before.append(kind === "delete" ? element("del", "", text) : text);
    }
    const row = element("div", "");
    row.append(element("dt", "", label), before, after);
    list.append(row);
  }
}

const changes = document.getElementById("changes");
if (changes) showChanges(changes);
