import "./style.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const IS_TAURI = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

async function safeInvoke(cmd: string, args?: Record<string, unknown>): Promise<void> {
  if (!IS_TAURI) return;
  try {
    await invoke(cmd, args);
  } catch (err) {
    console.warn(`Tauri invoke(${cmd}) failed:`, err);
  }
}

type CharacterId = "chiikawa" | "hachiware" | "usagi" | "shisa" | "momonga" | "kani" | "rakko";
type PetState = "walk" | "idle" | "crouch" | "air" | "land" | "drag" | "eat_parfait" | "rap";

interface CharacterSpec {
  id: CharacterId;
  name: string;
  spriteUrl: string;
  specialSpriteUrl?: string;
  speed: number;
  jumpPower: number;
  gravity: number;
  jumpChance: number;
  scale: number;
  headTopRatio?: number;
  quotes: [string, string, string];
}

interface HitRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface PropPositions {
  tree_x_ratio: number;
  gift_x_ratios: number[];
  parfait_x_ratio?: number | null;
  binyoyo_x_ratio?: number | null;
}

interface InitialSettings {
  power_saver?: boolean;
  characters?: Record<string, boolean>;
  props?: Record<string, boolean>;
  prop_positions?: PropPositions | null;
}

const CHARACTER_SPECS: CharacterSpec[] = [
  {
    id: "chiikawa",
    name: "치이카와",
    spriteUrl: "/sprites/chiikawa.png",
    speed: 48,
    jumpPower: 340,
    gravity: 920,
    jumpChance: 0.34,
    // Canon baseline: smallest & roundest of the trio
    scale: 0.96,
    quotes: ["와... 와아...!", "이야다...!", "선물... 우와아~!"],
  },
  {
    id: "hachiware",
    name: "하치와레",
    spriteUrl: "/sprites/hachiware.png",
    speed: 56,
    jumpPower: 365,
    gravity: 930,
    jumpChance: 0.38,
    // Same face size as Chiikawa, slightly taller with cat ears
    scale: 1.0,
    quotes: ["어떻게든 될 거야!", "메리 크리스마스야!", "같이 선물을 열어볼까?"],
  },
  {
    id: "usagi",
    name: "우사기",
    spriteUrl: "/sprites/usagi.png",
    specialSpriteUrl: "/sprites/usagi_rap.png",
    speed: 74,
    jumpPower: 430,
    gravity: 960,
    jumpChance: 0.48,
    // Slightly bigger face/body than Chiikawa & Hachiware (also compensates for floppy ears)
    scale: 1.04,
    quotes: ["야하!!", "우라라라라!!", "하아? 프리이~!"],
  },
  {
    id: "shisa",
    name: "시사",
    spriteUrl: "/sprites/shisa.png",
    speed: 54,
    jumpPower: 355,
    gravity: 920,
    jumpChance: 0.32,
    // Compensate for wide lion mane so face matches Chiikawa-tribe standard size
    scale: 1.08,
    quotes: ["열심히 하겠습니다!", "오늘도 화이팅이에요!", "산타 아르바이트 중!"],
  },
  {
    id: "momonga",
    name: "모몽가",
    spriteUrl: "/sprites/momonga.png",
    speed: 60,
    jumpPower: 390,
    gravity: 800, // Slightly floatier flying-squirrel gravity!
    jumpChance: 0.42,
    // Compensate for huge fluffy tail so face matches Chiikawa-tribe standard size
    scale: 1.16,
    headTopRatio: 0.8,
    quotes: ["날 귀여워해 줘!", "선물 전부 내 거야!", "봐봐, 나 귀엽지?"],
  },
  {
    id: "kani",
    name: "카니",
    spriteUrl: "/sprites/kani.png",
    speed: 50,
    jumpPower: 345,
    gravity: 910,
    jumpChance: 0.35,
    // Compensate for crab-claw headband height so face matches Chiikawa-tribe standard size
    scale: 1.03,
    quotes: ["어서 오세요~!", "이 책 재밌어요!", "같이 놀아요~!"],
  },
  {
    id: "rakko",
    name: "랏코",
    spriteUrl: "/sprites/rakko.png",
    specialSpriteUrl: "/sprites/rakko_parfait.png",
    speed: 58,
    jumpPower: 385,
    gravity: 930,
    jumpChance: 0.36,
    // Official anime/manga sheets show Rakko's core head/body is ~1.00-1.05x of Chiikawa/Hachiware
    // (spiky fur already fills the sprite cell generously, so 0.98 matches canon head size)
    scale: 0.98,
    quotes: ["일격에 끝내지.", "딸기 파르페... 최고군.", "긴장을 늦추지 마라!"],
  },
];

const FRAME_SIZE = 256;
const DRAW_SIZE = 122;
// Window is sized to monitor.work_area() (already excludes macOS Dock & Windows Taskbar),
// so characters stand cleanly right above the Dock / Taskbar with a tiny margin!
const FLOOR_MARGIN = 6;
const SIDE_MARGIN = 18;

interface Particle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
  maxLife: number;
  glyph: string;
  size: number;
}

interface Snowflake {
  x: number;
  y: number;
  r: number;
  vy: number;
  drift: number;
  phase: number;
}

// --- Static / Interactive Floor Props (Christmas Tree, Gift Boxes, Strawberry Parfait & Binyoyo with Gravity!) ---
class FloorProp {
  readonly kind: "tree" | "gift" | "parfait" | "binyoyo";
  image: HTMLImageElement;
  loaded = false;
  x: number;
  heightAboveFloor = 0;
  vy = 0;
  vx = 0;
  targetHeight: number;
  dragging = false;

  constructor(kind: "tree" | "gift" | "parfait" | "binyoyo", src: string, initialX: number, targetHeight: number) {
    this.kind = kind;
    this.x = initialX;
    this.targetHeight = targetHeight;
    this.image = new Image();
    this.image.onload = () => {
      this.loaded = true;
    };
    this.image.src = src;
  }

  getDrawDims(): { w: number; h: number } {
    if (!this.loaded || this.image.naturalHeight === 0) {
      return { w: this.targetHeight, h: this.targetHeight };
    }
    const aspect = this.image.naturalWidth / this.image.naturalHeight;
    return { w: this.targetHeight * aspect, h: this.targetHeight };
  }

  getHitRect(floorY: number): HitRect {
    const { w, h } = this.getDrawDims();
    return {
      x: this.x - w / 2,
      y: floorY - this.heightAboveFloor - h,
      w,
      h,
    };
  }

  containsPoint(px: number, py: number, floorY: number): boolean {
    const r = this.getHitRect(floorY);
    return px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h;
  }

  bounce(power = 180): void {
    if (this.dragging) return;
    if (this.heightAboveFloor <= 1) {
      this.vy = power;
    }
  }

  update(dt: number, stageWidth: number): void {
    const { w } = this.getDrawDims();
    const minX = w / 2 + 12;
    const maxX = Math.max(minX + 10, stageWidth - w / 2 - 12);

    if (this.dragging) {
      this.x = Math.max(minX, Math.min(maxX, this.x));
      return;
    }

    if (this.heightAboveFloor > 0 || this.vy !== 0) {
      this.x += this.vx * dt;
      this.heightAboveFloor += this.vy * dt;
      this.vy -= 1050 * dt;

      if (this.x < minX) {
        this.x = minX;
        this.vx = Math.abs(this.vx) * 0.5;
      } else if (this.x > maxX) {
        this.x = maxX;
        this.vx = -Math.abs(this.vx) * 0.5;
      }

      if (this.heightAboveFloor <= 0) {
        this.heightAboveFloor = 0;
        if (Math.abs(this.vy) > 120) {
          this.vy = -this.vy * 0.28; // Cute little bounce on landing!
          this.vx *= 0.5;
        } else {
          this.vy = 0;
          this.vx = 0;
        }
      }
    } else {
      this.x = Math.max(minX, Math.min(maxX, this.x));
    }
  }

  draw(ctx: CanvasRenderingContext2D, floorY: number): void {
    if (!this.loaded) return;
    const { w, h } = this.getDrawDims();

    // Soft ground shadow
    const shadowScale = Math.max(0.35, 1 - this.heightAboveFloor / 260);
    ctx.save();
    ctx.fillStyle = `rgba(60, 35, 35, ${0.15 * shadowScale})`;
    ctx.beginPath();
    ctx.ellipse(
      this.x,
      floorY - 3,
      w * 0.38 * shadowScale,
      (this.kind === "tree" ? 8 : 5) * shadowScale,
      0,
      0,
      Math.PI * 2
    );
    ctx.fill();
    ctx.restore();

    const drawX = this.x - w / 2;
    const drawY = floorY - this.heightAboveFloor - h;
    ctx.drawImage(this.image, drawX, drawY, w, h);
  }
}

const PARFAIT_SEQ: Array<[number, number, number]> = [
  [0, 0, 0.7],  // Staring seriously at the parfait
  [0, 1, 0.55], // Scooping a bite
  [0, 2, 0.6],  // Chewing with puffed cheeks
  [0, 3, 0.75], // Savoring with cream dot by mouth
  [1, 0, 0.7],  // Signature blissful cheek-squishing expression!
  [1, 1, 0.45], // Tilt left rubbing cheeks
  [1, 2, 0.45], // Tilt right rubbing cheeks
  [1, 1, 0.45], // Tilt left again
  [1, 2, 0.45], // Tilt right again
  [1, 3, 0.85], // Satisfied smile
];
const PARFAIT_TOTAL_DURATION = PARFAIT_SEQ.reduce((acc, [, , d]) => acc + d, 0);

const RAP_SEQ: Array<[number, number, number]> = [
  [0, 0, 0.45], // Cool beat nod
  [0, 1, 0.48], // Shout rap gesture
  [0, 2, 0.45], // Mic groove bounce
  [0, 3, 0.55], // Signature jump rap ("Ura- yeah yeah!")
  [1, 0, 0.42], // Low hip-hop crouch bounce
  [1, 1, 0.55], // Cool sunglasses adjust
  [1, 2, 0.55], // High energetic jump rap
  [0, 1, 0.45], // Flow continuation
  [0, 3, 0.55], // Second hype jump rap!
  [1, 2, 0.5],  // Climax shout!
  [1, 3, 0.7],  // Smooth landing pose
];
const RAP_TOTAL_DURATION = RAP_SEQ.reduce((acc, [, , d]) => acc + d, 0);

// --- Characters with Real Floor Gravity ---
class Pet {
  readonly spec: CharacterSpec;
  image: HTMLImageElement;
  loaded = false;
  specialImage: HTMLImageElement | null = null;
  specialLoaded = false;
  enabled = true;

  x: number;
  heightAboveFloor = 0; // 0 = standing on bottom floor, positive = up in the air!
  vx = 0;
  vy = 0; // Upward velocity (positive = moving up, negative = falling with gravity)
  facing: 1 | -1 = 1;

  state: PetState = "walk";
  stateTimer = 0;
  animTime = 0;
  walkFrame = 0;
  specialElapsed = 0;
  specialSparkled = false;

  speechText: string | null = null;
  speechTimer = 0;
  speechDuration = 3.2;
  lastQuoteIdx = -1;

  constructor(spec: CharacterSpec, initialX: number) {
    this.spec = spec;
    this.x = initialX;
    this.facing = Math.random() < 0.5 ? 1 : -1;
    this.stateTimer = 1.4 + Math.random() * 2.6;
    this.animTime = Math.random() * 4;

    this.image = new Image();
    this.image.onload = () => {
      this.loaded = true;
    };
    this.image.src = spec.spriteUrl;

    if (spec.specialSpriteUrl) {
      this.specialImage = new Image();
      this.specialImage.onload = () => {
        this.specialLoaded = true;
      };
      this.specialImage.src = spec.specialSpriteUrl;
    }
  }

  get drawSize(): number {
    return DRAW_SIZE * this.spec.scale;
  }

  getHitRect(floorY: number): HitRect {
    const size = this.drawSize;
    const w = size * 0.84;
    const h = size * 0.92;
    return {
      x: this.x - w / 2,
      y: floorY - this.heightAboveFloor - h,
      w,
      h,
    };
  }

  say(customText?: string): void {
    if (!this.enabled) return;
    if (customText) {
      this.speechText = customText;
    } else {
      const count = this.spec.quotes.length;
      let idx = Math.floor(Math.random() * count);
      if (idx === this.lastQuoteIdx && count > 1) {
        idx = (idx + 1) % count;
      }
      this.lastQuoteIdx = idx;
      this.speechText = this.spec.quotes[idx];
    }
    this.speechDuration = 3.2;
    this.speechTimer = this.speechDuration;
  }

  triggerJump(boost = 1.0): void {
    if (
      !this.enabled ||
      this.state === "drag" ||
      this.state === "air" ||
      this.state === "eat_parfait" ||
      this.state === "rap"
    ) {
      return;
    }
    this.state = "crouch";
    this.stateTimer = 0.1;
    this.vy = this.spec.jumpPower * boost;
  }

  startEatingParfait(parfaitX: number): void {
    if (!this.enabled || !this.specialLoaded) return;
    this.x = Math.max(SIDE_MARGIN + 56, Math.min(stageWidth - SIDE_MARGIN - 56, parfaitX - 14));
    this.heightAboveFloor = 0;
    this.vx = 0;
    this.vy = 0;
    this.facing = 1;
    this.state = "eat_parfait";
    this.specialElapsed = 0;
    this.specialSparkled = false;
    this.say("딸기 파르페... 최고군.");
  }

  startRapping(binyoyoX: number): void {
    if (!this.enabled || !this.specialLoaded) return;
    this.x = Math.max(SIDE_MARGIN + 56, Math.min(stageWidth - SIDE_MARGIN - 56, binyoyoX));
    this.heightAboveFloor = 0;
    this.vx = 0;
    this.vy = 0;
    this.facing = 1;
    this.state = "rap";
    this.specialElapsed = 0;
    this.specialSparkled = false;
    this.say("우라- yeah yeah!");
  }

  containsPoint(px: number, py: number, floorY: number): boolean {
    if (!this.enabled) return false;
    const r = this.getHitRect(floorY);
    return px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h;
  }

  update(dt: number, stageWidth: number): void {
    if (!this.enabled) return;

    this.animTime += dt;
    if (this.speechTimer > 0) {
      this.speechTimer -= dt;
      if (this.speechTimer <= 0) {
        this.speechTimer = 0;
        this.speechText = null;
      }
    }

    const halfW = this.drawSize * 0.38;
    const minX = halfW + SIDE_MARGIN;
    const maxX = Math.max(minX + 20, stageWidth - halfW - SIDE_MARGIN);

    if (this.state === "drag") {
      this.x = Math.max(minX, Math.min(maxX, this.x));
      return;
    }

    if (this.state === "eat_parfait") {
      this.x = Math.max(minX, Math.min(maxX, this.x));
      this.specialElapsed += dt;
      if (!this.specialSparkled && this.specialElapsed >= 2.6) {
        this.specialSparkled = true;
        spawnSparkles(this.x + 12, getFloorY() - this.drawSize * 0.72, 6);
      }
      if (this.specialElapsed >= PARFAIT_TOTAL_DURATION) {
        this.state = "idle";
        this.stateTimer = 0.8 + Math.random() * 0.8;
      }
      return;
    }

    if (this.state === "rap") {
      this.x = Math.max(minX, Math.min(maxX, this.x));
      this.specialElapsed += dt;
      if (!this.specialSparkled && this.specialElapsed >= 2.4) {
        this.specialSparkled = true;
        this.say("야하!! 프리이~!");
        spawnSparkles(this.x, getFloorY() - this.drawSize * 0.8, 6);
      }
      if (this.specialElapsed >= RAP_TOTAL_DURATION) {
        this.state = "idle";
        this.stateTimer = 0.7 + Math.random() * 0.7;
      }
      return;
    }

    if (this.state === "crouch") {
      this.stateTimer -= dt;
      if (this.stateTimer <= 0) {
        this.state = "air";
        if (this.vy <= 0) {
          this.vy = this.spec.jumpPower;
        }
        this.vx = this.facing * this.spec.speed * 0.95;
      }
      return;
    }

    if (this.state === "air") {
      this.x += this.vx * dt;
      this.heightAboveFloor += this.vy * dt;
      this.vy -= this.spec.gravity * dt;

      if (this.x <= minX) {
        this.x = minX;
        this.facing = 1;
        this.vx = Math.abs(this.vx) * 0.7;
      } else if (this.x >= maxX) {
        this.x = maxX;
        this.facing = -1;
        this.vx = -Math.abs(this.vx) * 0.7;
      }

      if (this.heightAboveFloor <= 0) {
        this.heightAboveFloor = 0;
        this.vy = 0;
        this.vx = 0;
        this.state = "land";
        this.stateTimer = 0.16;
      }
      return;
    }

    if (this.state === "land") {
      this.stateTimer -= dt;
      if (this.stateTimer <= 0) {
        this.pickNextBehavior();
      }
      return;
    }

    if (this.state === "idle") {
      this.stateTimer -= dt;
      if (this.stateTimer <= 0) {
        this.pickNextBehavior();
      }
      return;
    }

    // Walking along the bottom floor across the entire screen width!
    this.x += this.facing * this.spec.speed * dt;
    this.walkFrame = Math.floor(this.animTime * 6.5) % 4;

    if (this.x <= minX) {
      this.x = minX;
      this.facing = 1;
    } else if (this.x >= maxX) {
      this.x = maxX;
      this.facing = -1;
    }

    this.stateTimer -= dt;
    if (this.stateTimer <= 0) {
      this.pickNextBehavior();
    }
  }

  private pickNextBehavior(): void {
    const r = Math.random();
    if (r < this.spec.jumpChance) {
      if (Math.random() < 0.35) {
        this.facing = this.facing === 1 ? -1 : 1;
      }
      this.triggerJump(0.92 + Math.random() * 0.22);
    } else if (r < this.spec.jumpChance + 0.22) {
      this.state = "idle";
      this.stateTimer = 0.7 + Math.random() * 1.5;
    } else {
      this.state = "walk";
      if (Math.random() < 0.4) {
        this.facing = this.facing === 1 ? -1 : 1;
      }
      this.stateTimer = 2.0 + Math.random() * 3.6;
    }
  }

  draw(ctx: CanvasRenderingContext2D, floorY: number): void {
    if (!this.enabled || !this.loaded) return;

    const size = this.drawSize;

    // Special eating-parfait animation for Rakko / rapping animation for Usagi
    if (
      (this.state === "eat_parfait" || this.state === "rap") &&
      this.specialImage &&
      this.specialLoaded
    ) {
      const seq = this.state === "rap" ? RAP_SEQ : PARFAIT_SEQ;
      let row = 1;
      let col = 3;
      let acc = 0;
      for (const [r, c, dur] of seq) {
        acc += dur;
        if (this.specialElapsed < acc) {
          row = r;
          col = c;
          break;
        }
      }

      // Add a lively hop on Usagi's jump-rap frames!
      const hopY =
        this.state === "rap" && ((row === 0 && col === 3) || (row === 1 && col === 2))
          ? -14
          : this.state === "rap"
          ? Math.sin(this.specialElapsed * 14) * 2.5
          : 0;

      ctx.save();
      ctx.fillStyle = "rgba(60, 35, 35, 0.15)";
      ctx.beginPath();
      ctx.ellipse(
        this.x + (this.state === "eat_parfait" ? 4 : 0),
        floorY - 4,
        size * (this.state === "eat_parfait" ? 0.34 : 0.28),
        5.5,
        0,
        0,
        Math.PI * 2
      );
      ctx.fill();
      ctx.restore();

      // Match special-sprite face/body size to normal Santa sprite
      // (Rap Usagi's upright ears and Parfait Rakko's parfait glass reduce head fill in their cells)
      const renderSize =
        this.state === "rap"
          ? size * 1.11
          : this.state === "eat_parfait"
          ? size * 1.05
          : size;
      const drawY = floorY - renderSize + hopY;
      ctx.save();
      ctx.translate(this.x, drawY + renderSize / 2);
      ctx.drawImage(
        this.specialImage,
        col * FRAME_SIZE,
        row * FRAME_SIZE,
        FRAME_SIZE,
        FRAME_SIZE,
        -renderSize / 2,
        -renderSize / 2,
        renderSize,
        renderSize
      );
      ctx.restore();
      return;
    }

    let row = 0;
    let col = 0;
    let bobY = 0;

    if (this.state === "walk") {
      row = 0;
      col = this.walkFrame;
      bobY = this.walkFrame % 2 === 1 ? -2.5 : 0;
    } else if (this.state === "idle") {
      row = 0;
      col = 1;
      bobY = Math.sin(this.animTime * 4) * 1.5;
    } else if (this.state === "crouch") {
      row = 1;
      col = 0;
    } else if (this.state === "air") {
      row = 1;
      col = this.vy > 80 ? 1 : 2;
    } else if (this.state === "land") {
      row = 1;
      col = 3;
    } else if (this.state === "drag") {
      row = 1;
      col = 2;
      bobY = Math.sin(this.animTime * 14) * 2;
    }

    // Soft ground shadow on the bottom floor
    const shadowScale = Math.max(0.3, 1 - this.heightAboveFloor / 320);
    ctx.save();
    ctx.fillStyle = `rgba(60, 35, 35, ${0.15 * shadowScale})`;
    ctx.beginPath();
    ctx.ellipse(
      this.x,
      floorY - 4,
      size * 0.26 * shadowScale,
      5.5 * shadowScale,
      0,
      0,
      Math.PI * 2
    );
    ctx.fill();
    ctx.restore();

    // Draw sprite
    const drawY = floorY - this.heightAboveFloor - size + bobY;
    ctx.save();
    ctx.translate(this.x, drawY + size / 2);
    if (this.facing === -1) {
      ctx.scale(-1, 1);
    }
    ctx.drawImage(
      this.image,
      col * FRAME_SIZE,
      row * FRAME_SIZE,
      FRAME_SIZE,
      FRAME_SIZE,
      -size / 2,
      -size / 2,
      size,
      size
    );
    ctx.restore();
  }

  drawSpeechBubble(ctx: CanvasRenderingContext2D, canvasWidth: number, floorY: number): void {
    if (!this.enabled || !this.speechText || this.speechTimer <= 0) return;

    const elapsed = this.speechDuration - this.speechTimer;
    const fadeIn = Math.min(1, elapsed / 0.16);
    const fadeOut = Math.min(1, this.speechTimer / 0.35);
    const alpha = Math.min(fadeIn, fadeOut);
    const popScale = 0.88 + 0.12 * Math.min(1, elapsed / 0.14);

    const font =
      '700 12px -apple-system, BlinkMacSystemFont, "Segoe UI", "Apple SD Gothic Neo", "Malgun Gothic", sans-serif';
    ctx.save();
    ctx.font = font;
    const textW = ctx.measureText(this.speechText).width;
    const padX = 11;
    const bubbleW = Math.max(54, textW + padX * 2);
    const bubbleH = 28;
    const radius = 12;

    const size = this.drawSize;
    const headTopRatio =
      this.state === "rap"
        ? 0.99
        : this.state === "eat_parfait"
        ? 0.91
        : this.spec.headTopRatio ?? 0.86;
    const headTopY = floorY - this.heightAboveFloor - size * headTopRatio;

    const cx = Math.max(bubbleW / 2 + 8, Math.min(canvasWidth - bubbleW / 2 - 8, this.x));
    const bubbleBottom = Math.max(bubbleH + 8, headTopY - 8);
    const bubbleTop = bubbleBottom - bubbleH;
    const left = cx - bubbleW / 2;

    const tailTipX = Math.max(left + 12, Math.min(left + bubbleW - 12, this.x));

    ctx.globalAlpha = alpha;
    ctx.translate(cx, bubbleBottom);
    ctx.scale(popScale, popScale);
    ctx.translate(-cx, -bubbleBottom);

    ctx.shadowColor = "rgba(85, 50, 45, 0.18)";
    ctx.shadowBlur = 8;
    ctx.shadowOffsetY = 2;

    ctx.beginPath();
    ctx.moveTo(left + radius, bubbleTop);
    ctx.lineTo(left + bubbleW - radius, bubbleTop);
    ctx.quadraticCurveTo(left + bubbleW, bubbleTop, left + bubbleW, bubbleTop + radius);
    ctx.lineTo(left + bubbleW, bubbleBottom - radius);
    ctx.quadraticCurveTo(left + bubbleW, bubbleBottom, left + bubbleW - radius, bubbleBottom);
    ctx.lineTo(tailTipX + 5, bubbleBottom);
    ctx.lineTo(tailTipX, bubbleBottom + 6);
    ctx.lineTo(tailTipX - 5, bubbleBottom);
    ctx.lineTo(left + radius, bubbleBottom);
    ctx.quadraticCurveTo(left, bubbleBottom, left, bubbleBottom - radius);
    ctx.lineTo(left, bubbleTop + radius);
    ctx.quadraticCurveTo(left, bubbleTop, left + radius, bubbleTop);
    ctx.closePath();

    ctx.fillStyle = "rgba(255, 252, 248, 0.96)";
    ctx.fill();

    ctx.shadowColor = "transparent";
    ctx.lineWidth = 1.8;
    ctx.strokeStyle = "#5c3b36";
    ctx.stroke();

    ctx.fillStyle = "#4a2e2a";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(this.speechText, cx, bubbleTop + bubbleH / 2 + 0.5);
    ctx.restore();
  }
}

// --- Bootstrap Widget ---
const canvas = document.getElementById("stage") as HTMLCanvasElement;
const ctx = canvas.getContext("2d")!;

let stageWidth = window.innerWidth;
let stageHeight = window.innerHeight;
const getFloorY = () => Math.max(160, stageHeight - FLOOR_MARGIN);

function resizeCanvas(): void {
  const dpr = window.devicePixelRatio || 1;
  stageWidth = window.innerWidth;
  stageHeight = window.innerHeight;
  canvas.width = Math.round(stageWidth * dpr);
  canvas.height = Math.round(stageHeight * dpr);
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
}
resizeCanvas();
window.addEventListener("resize", resizeCanvas);

// Props: Christmas Tree, 3 Gift Boxes, Strawberry Parfait & Binyoyo sitting on the bottom floor
let showTree = true;
let showGifts = true;
let showParfait = true;
let showBinyoyo = true;
let showSnow = true;

const treeProp = new FloorProp("tree", "/props/tree.png", Math.max(160, stageWidth - 150), 215);
const giftProps: FloorProp[] = [
  new FloorProp("gift", "/props/gift_1.png", Math.max(90, stageWidth - 255), 58),
  new FloorProp("gift", "/props/gift_2.png", Math.max(130, stageWidth - 200), 62),
  new FloorProp("gift", "/props/gift_3.png", Math.max(210, stageWidth - 65), 56),
];
const parfaitProp = new FloorProp("parfait", "/props/parfait.png", Math.max(120, stageWidth * 0.25), 76);
const binyoyoProp = new FloorProp("binyoyo", "/props/binyoyo.png", Math.max(190, stageWidth * 0.42), 36);

// Characters standing on the bottom floor
const pets: Pet[] = CHARACTER_SPECS.map((spec, idx) => {
  const spacingX = Math.max(140, (stageWidth - 240) / (CHARACTER_SPECS.length + 1));
  return new Pet(spec, 90 + spacingX * (idx + 1));
});

// Particles & Snowflakes
const particles: Particle[] = [];
const GLYPHS = ["✨", "⭐", "❤️", "❄️", "🎁"];

function spawnSparkles(x: number, y: number, count = 4): void {
  for (let i = 0; i < count; i++) {
    const angle = -Math.PI * (0.2 + Math.random() * 0.6);
    const speed = 45 + Math.random() * 65;
    particles.push({
      x: x + (Math.random() - 0.5) * 28,
      y: y + (Math.random() - 0.5) * 16,
      vx: Math.cos(angle) * speed,
      vy: Math.sin(angle) * speed,
      life: 0,
      maxLife: 0.65 + Math.random() * 0.35,
      glyph: GLYPHS[Math.floor(Math.random() * GLYPHS.length)],
      size: 13 + Math.random() * 6,
    });
  }
}

const snowflakes: Snowflake[] = Array.from({ length: 36 }, () => ({
  x: Math.random() * stageWidth,
  y: Math.random() * stageHeight,
  r: 1.6 + Math.random() * 2.6,
  vy: 22 + Math.random() * 28,
  drift: 12 + Math.random() * 16,
  phase: Math.random() * Math.PI * 2,
}));

// Suppress default browser context menu on canvas
canvas.addEventListener("contextmenu", (e) => e.preventDefault());

// --- Pointer Interaction (Left-Click Jump/Bounce, Drag up into air -> Gravity Drop!) ---
let draggedPet: Pet | null = null;
let draggedProp: FloorProp | null = null;
let dragStartX = 0;
let dragStartY = 0;
let lastPointerX = 0;
let lastPointerY = 0;
let pointerVelX = 0;
let pointerVelY = 0;
let didDragMove = false;

canvas.addEventListener("pointerdown", (e) => {
  if (e.button !== 0) return;

  const rect = canvas.getBoundingClientRect();
  const px = e.clientX - rect.left;
  const py = e.clientY - rect.top;
  const floorY = getFloorY();

  // Check characters first (they stand in front of the tree)
  for (let i = pets.length - 1; i >= 0; i--) {
    const pet = pets[i];
    if (pet.containsPoint(px, py, floorY)) {
      draggedPet = pet;
      dragStartX = px;
      dragStartY = py;
      lastPointerX = px;
      lastPointerY = py;
      pointerVelX = 0;
      pointerVelY = 0;
      didDragMove = false;
      canvas.setPointerCapture(e.pointerId);
      return;
    }
  }

  // Check Binyoyo
  if (showBinyoyo && binyoyoProp.containsPoint(px, py, floorY)) {
    draggedProp = binyoyoProp;
    dragStartX = px;
    dragStartY = py;
    lastPointerX = px;
    lastPointerY = py;
    pointerVelX = 0;
    pointerVelY = 0;
    didDragMove = false;
    canvas.setPointerCapture(e.pointerId);
    return;
  }

  // Check Strawberry Parfait
  if (showParfait && parfaitProp.containsPoint(px, py, floorY)) {
    draggedProp = parfaitProp;
    dragStartX = px;
    dragStartY = py;
    lastPointerX = px;
    lastPointerY = py;
    pointerVelX = 0;
    pointerVelY = 0;
    didDragMove = false;
    canvas.setPointerCapture(e.pointerId);
    return;
  }

  // Check gift boxes
  if (showGifts) {
    for (let i = giftProps.length - 1; i >= 0; i--) {
      const g = giftProps[i];
      if (g.containsPoint(px, py, floorY)) {
        draggedProp = g;
        dragStartX = px;
        dragStartY = py;
        lastPointerX = px;
        lastPointerY = py;
        pointerVelX = 0;
        pointerVelY = 0;
        didDragMove = false;
        canvas.setPointerCapture(e.pointerId);
        return;
      }
    }
  }

  // Check Christmas tree
  if (showTree && treeProp.containsPoint(px, py, floorY)) {
    draggedProp = treeProp;
    dragStartX = px;
    dragStartY = py;
    lastPointerX = px;
    lastPointerY = py;
    pointerVelX = 0;
    pointerVelY = 0;
    didDragMove = false;
    canvas.setPointerCapture(e.pointerId);
  }
});

canvas.addEventListener("pointermove", (e) => {
  if (!draggedPet && !draggedProp) return;
  const rect = canvas.getBoundingClientRect();
  const px = e.clientX - rect.left;
  const py = e.clientY - rect.top;
  const floorY = getFloorY();

  pointerVelX = (px - lastPointerX) * 28;
  pointerVelY = (lastPointerY - py) * 28; // positive = upward
  lastPointerX = px;
  lastPointerY = py;

  if (!didDragMove && Math.hypot(px - dragStartX, py - dragStartY) > 6) {
    didDragMove = true;
    if (draggedPet) {
      draggedPet.state = "drag";
      draggedPet.vx = 0;
      draggedPet.vy = 0;
    }
    if (draggedProp) {
      draggedProp.dragging = true;
      draggedProp.vx = 0;
      draggedProp.vy = 0;
    }
  }

  if (didDragMove) {
    if (draggedPet) {
      draggedPet.x = px;
      draggedPet.heightAboveFloor = Math.max(
        0,
        Math.min(floorY - 60, floorY - py - draggedPet.drawSize * 0.42)
      );
    } else if (draggedProp) {
      draggedProp.x = px;
      const { h } = draggedProp.getDrawDims();
      draggedProp.heightAboveFloor = Math.max(0, Math.min(floorY - 60, floorY - py - h * 0.5));
    }
  }
});

function releaseDrag(): void {
  const floorY = getFloorY();

  if (draggedPet) {
    const pet = draggedPet;
    draggedPet = null;

    if (!didDragMove) {
      pet.triggerJump(1.12);
      pet.say();
      spawnSparkles(pet.x, floorY - pet.heightAboveFloor - pet.drawSize * 0.7, 5);
    } else {
      // Drop from the air with real gravity!
      pet.state = "air";
      pet.vx = Math.max(-360, Math.min(360, pointerVelX * 0.45));
      pet.vy = Math.max(-180, Math.min(340, pointerVelY * 0.35));
      if (Math.abs(pet.vx) > 20) {
        pet.facing = pet.vx > 0 ? 1 : -1;
      }
      pet.say();
    }
  }

  if (draggedProp) {
    const prop = draggedProp;
    draggedProp = null;
    prop.dragging = false;

    if (!didDragMove) {
      prop.bounce(prop.kind === "tree" ? 135 : 220);
      const { h } = prop.getDrawDims();
      spawnSparkles(prop.x, floorY - prop.heightAboveFloor - h * 0.75, 5);
    } else {
      prop.vx = Math.max(-280, Math.min(280, pointerVelX * 0.4));
      prop.vy = Math.max(-150, Math.min(260, pointerVelY * 0.3));
      propPositionsDirty = true;
    }
  }
}

let propPositionsDirty = false;
let savedPropRatios: PropPositions | null = null;

function applyPropRatios(ratios: PropPositions): void {
  if (stageWidth <= 0) return;
  if (Number.isFinite(ratios.tree_x_ratio)) {
    treeProp.x = Math.max(40, Math.min(stageWidth - 40, ratios.tree_x_ratio * stageWidth));
  }
  if (Array.isArray(ratios.gift_x_ratios)) {
    giftProps.forEach((g, idx) => {
      const r = ratios.gift_x_ratios[idx];
      if (typeof r === "number" && Number.isFinite(r)) {
        g.x = Math.max(30, Math.min(stageWidth - 30, r * stageWidth));
      }
    });
  }
  if (typeof ratios.parfait_x_ratio === "number" && Number.isFinite(ratios.parfait_x_ratio)) {
    parfaitProp.x = Math.max(40, Math.min(stageWidth - 40, ratios.parfait_x_ratio * stageWidth));
  }
  if (typeof ratios.binyoyo_x_ratio === "number" && Number.isFinite(ratios.binyoyo_x_ratio)) {
    binyoyoProp.x = Math.max(40, Math.min(stageWidth - 40, ratios.binyoyo_x_ratio * stageWidth));
  }
}

function flushPropPositionsIfSettled(): void {
  if (!propPositionsDirty || !IS_TAURI || stageWidth <= 0) return;
  const allProps = [treeProp, parfaitProp, binyoyoProp, ...giftProps];
  const anyMoving = allProps.some(
    (p) => p.dragging || p.heightAboveFloor > 0 || Math.abs(p.vx) > 0.5 || Math.abs(p.vy) > 0.5
  );
  if (anyMoving) return;

  propPositionsDirty = false;
  const positions: PropPositions = {
    tree_x_ratio: Math.max(0.02, Math.min(0.98, treeProp.x / stageWidth)),
    gift_x_ratios: giftProps.map((g) => Math.max(0.02, Math.min(0.98, g.x / stageWidth))),
    parfait_x_ratio: Math.max(0.02, Math.min(0.98, parfaitProp.x / stageWidth)),
    binyoyo_x_ratio: Math.max(0.02, Math.min(0.98, binyoyoProp.x / stageWidth)),
  };
  savedPropRatios = positions;
  void safeInvoke("save_prop_positions", { positions });
}

canvas.addEventListener("pointerup", releaseDrag);
canvas.addEventListener("pointercancel", releaseDrag);

function jumpAll(): void {
  const floorY = getFloorY();
  pets.forEach((pet, idx) => {
    if (!pet.enabled) return;
    setTimeout(() => {
      pet.triggerJump(1.12);
      spawnSparkles(pet.x, floorY - pet.drawSize * 0.7, 3);
    }, idx * 70);
  });
}

let targetFps = 60;
let isPaused = false;
let rafId: number | null = null;
let lastRenderTime = 0;

// --- Listen to `present` Tray Icon Right-Click Menu Events ---
if (IS_TAURI) {
  void listen<{ id: CharacterId; enabled: boolean }>("tray-toggle-char", (event) => {
    const { id, enabled } = event.payload;
    const pet = pets.find((p) => p.spec.id === id);
    if (!pet) return;
    pet.enabled = enabled;
    if (enabled) {
      pet.heightAboveFloor = 140;
      pet.state = "air";
      pet.vy = 0;
      pet.say();
      spawnSparkles(pet.x, getFloorY() - 180, 4);
    }
  });

  void listen<{ id: "tree" | "gifts" | "parfait" | "binyoyo" | "snow"; enabled: boolean }>("tray-toggle-prop", (event) => {
    const { id, enabled } = event.payload;
    if (id === "tree") {
      showTree = enabled;
      if (enabled) {
        treeProp.heightAboveFloor = 120;
        treeProp.vy = 0;
      }
    } else if (id === "gifts") {
      showGifts = enabled;
      if (enabled) {
        giftProps.forEach((g, idx) => {
          g.heightAboveFloor = 100 + idx * 35;
          g.vy = 0;
        });
      }
    } else if (id === "parfait") {
      showParfait = enabled;
      if (enabled) {
        parfaitProp.heightAboveFloor = 130;
        parfaitProp.vy = 0;
        parfaitProp.vx = 0;
      }
    } else if (id === "binyoyo") {
      showBinyoyo = enabled;
      if (enabled) {
        binyoyoProp.heightAboveFloor = 130;
        binyoyoProp.vy = 0;
        binyoyoProp.vx = 0;
      }
    } else if (id === "snow") {
      showSnow = enabled;
    }
  });

  void listen("tray-jump-all", () => {
    jumpAll();
  });

  void listen<string>("tray-notify", (event) => {
    const msg = event.payload;
    const speaker = pets.find((p) => p.enabled) ?? pets[0];
    if (speaker) {
      speaker.say(msg);
      speaker.triggerJump(1.0);
    }
  });

  void listen("tray-monitor-changed", () => {
    const syncAfterSwitch = () => {
      resizeCanvas();
      if (savedPropRatios) {
        applyPropRatios(savedPropRatios);
      }
      for (const flake of snowflakes) {
        flake.x = Math.random() * stageWidth;
        flake.y = Math.random() * stageHeight;
      }
    };
    syncAfterSwitch();
    setTimeout(syncAfterSwitch, 150);
  });

  void listen<boolean>("tray-visibility-changed", (event) => {
    setPaused(!event.payload);
  });

  void listen<boolean>("tray-power-saver", (event) => {
    targetFps = event.payload ? 30 : 60;
  });

  // Restore persisted settings (characters, props, prop positions, power saver FPS)
  void (async () => {
    try {
      const initial = await invoke<InitialSettings>("get_initial_state");
      if (initial.characters) {
        for (const pet of pets) {
          if (typeof initial.characters[pet.spec.id] === "boolean") {
            pet.enabled = initial.characters[pet.spec.id];
          }
        }
      }
      if (initial.props) {
        if (typeof initial.props.tree === "boolean") showTree = initial.props.tree;
        if (typeof initial.props.gifts === "boolean") showGifts = initial.props.gifts;
        if (typeof initial.props.parfait === "boolean") showParfait = initial.props.parfait;
        if (typeof initial.props.binyoyo === "boolean") showBinyoyo = initial.props.binyoyo;
        if (typeof initial.props.snow === "boolean") showSnow = initial.props.snow;
      }
      if (typeof initial.power_saver === "boolean") {
        targetFps = initial.power_saver ? 30 : 60;
      }
      if (initial.prop_positions) {
        savedPropRatios = initial.prop_positions;
        applyPropRatios(initial.prop_positions);
      }
    } catch (err) {
      console.warn("Failed to load initial settings:", err);
    }
  })();
}

// --- Sync Interactive Hit-Test Rects to Rust for Full-Screen Click-Through ---
let lastHitSync = 0;

function syncHitRects(now: number): void {
  if (!IS_TAURI || now - lastHitSync < 50) return;
  lastHitSync = now;

  const floorY = getFloorY();
  const rects: HitRect[] = [];

  if (showTree && treeProp.loaded) {
    rects.push(treeProp.getHitRect(floorY));
  }
  if (showGifts) {
    for (const g of giftProps) {
      if (g.loaded) rects.push(g.getHitRect(floorY));
    }
  }
  if (showParfait && parfaitProp.loaded) {
    rects.push(parfaitProp.getHitRect(floorY));
  }
  if (showBinyoyo && binyoyoProp.loaded) {
    rects.push(binyoyoProp.getHitRect(floorY));
  }
  for (const pet of pets) {
    if (pet.enabled) {
      rects.push(pet.getHitRect(floorY));
    }
  }

  void safeInvoke("update_hit_rects", {
    rects,
    dragging: draggedPet !== null || draggedProp !== null,
  });
}

// --- Main Render Loop (with Pause-on-Hide & FPS Cap) ---
let lastTime = performance.now();
let chatterCooldown = 2.0;

function setPaused(paused: boolean): void {
  if (isPaused === paused) return;
  isPaused = paused;
  if (paused) {
    if (rafId !== null) {
      cancelAnimationFrame(rafId);
      rafId = null;
    }
  } else {
    lastTime = performance.now();
    lastRenderTime = 0;
    if (rafId === null) {
      rafId = requestAnimationFrame(tick);
    }
  }
}

function tick(now: number): void {
  if (isPaused) {
    rafId = null;
    return;
  }

  const minFrameInterval = 1000 / targetFps;
  if (lastRenderTime > 0 && now - lastRenderTime < minFrameInterval - 1) {
    rafId = requestAnimationFrame(tick);
    return;
  }
  lastRenderTime = now;

  const dt = Math.min(0.05, (now - lastTime) / 1000);
  lastTime = now;
  const floorY = getFloorY();

  // Periodic spontaneous speech bubbles
  chatterCooldown -= dt;
  if (chatterCooldown <= 0) {
    const candidates = pets.filter((p) => p.enabled && !p.speechText);
    const activeCount = pets.filter((p) => p.enabled && p.speechText).length;
    if (candidates.length > 0 && activeCount < 2) {
      const chosen = candidates[Math.floor(Math.random() * candidates.length)];
      chosen.say();
    }
    chatterCooldown = 3.8 + Math.random() * 2.8;
  }

  ctx.clearRect(0, 0, stageWidth, stageHeight);

  // Gentle snowflakes across full screen
  if (showSnow) {
    ctx.save();
    for (const flake of snowflakes) {
      flake.y += flake.vy * dt;
      flake.phase += dt * 1.4;
      const fx = flake.x + Math.sin(flake.phase) * flake.drift;

      if (flake.y > stageHeight + 6) {
        flake.y = -6;
        flake.x = Math.random() * stageWidth;
      }

      ctx.fillStyle = "rgba(255, 255, 255, 0.82)";
      ctx.shadowColor = "rgba(180, 210, 255, 0.5)";
      ctx.shadowBlur = 4;
      ctx.beginPath();
      ctx.arc(fx, flake.y, flake.r, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  }

  // Draw Christmas Tree (behind characters & gifts)
  if (showTree) {
    treeProp.update(dt, stageWidth);
    treeProp.draw(ctx, floorY);
  }

  // Draw Gift Boxes on the bottom floor
  if (showGifts) {
    for (const g of giftProps) {
      g.update(dt, stageWidth);
      g.draw(ctx, floorY);
    }
  }

  // Draw Strawberry Parfait on the bottom floor
  if (showParfait) {
    parfaitProp.update(dt, stageWidth);
    parfaitProp.draw(ctx, floorY);
  }

  // Draw Binyoyo on the bottom floor
  if (showBinyoyo) {
    binyoyoProp.update(dt, stageWidth);
    binyoyoProp.draw(ctx, floorY);
  }

  // Update & draw characters on the bottom floor with gravity
  for (const pet of pets) {
    pet.update(dt, stageWidth);
  }

  // If Rakko touches the Strawberry Parfait on the floor, consume it & play his special eating motion!
  if (showParfait && parfaitProp.loaded && !parfaitProp.dragging && parfaitProp.heightAboveFloor <= 4) {
    const rakko = pets.find((p) => p.spec.id === "rakko");
    if (
      rakko &&
      rakko.enabled &&
      rakko.specialLoaded &&
      rakko.state !== "drag" &&
      rakko.state !== "eat_parfait" &&
      rakko.heightAboveFloor <= 12 &&
      Math.abs(rakko.x - parfaitProp.x) <= 44
    ) {
      showParfait = false;
      void safeInvoke("set_prop_enabled", { id: "parfait", enabled: false });
      rakko.startEatingParfait(parfaitProp.x);
      spawnSparkles(parfaitProp.x, floorY - 60, 5);
    }
  }

  // If Usagi touches Binyoyo on the floor, pick it up & play his sunglasses rap motion!
  if (showBinyoyo && binyoyoProp.loaded && !binyoyoProp.dragging && binyoyoProp.heightAboveFloor <= 4) {
    const usagi = pets.find((p) => p.spec.id === "usagi");
    if (
      usagi &&
      usagi.enabled &&
      usagi.specialLoaded &&
      usagi.state !== "drag" &&
      usagi.state !== "rap" &&
      usagi.heightAboveFloor <= 12 &&
      Math.abs(usagi.x - binyoyoProp.x) <= 44
    ) {
      showBinyoyo = false;
      void safeInvoke("set_prop_enabled", { id: "binyoyo", enabled: false });
      usagi.startRapping(binyoyoProp.x);
      spawnSparkles(binyoyoProp.x, floorY - 65, 6);
    }
  }
  const drawOrder = [...pets].sort((a, b) => a.heightAboveFloor - b.heightAboveFloor);
  for (const pet of drawOrder) {
    pet.draw(ctx, floorY);
  }

  // Draw speech bubbles above everything
  for (const pet of drawOrder) {
    pet.drawSpeechBubble(ctx, stageWidth, floorY);
  }

  // Sparkle particles
  for (let i = particles.length - 1; i >= 0; i--) {
    const p = particles[i];
    p.life += dt;
    if (p.life >= p.maxLife) {
      particles.splice(i, 1);
      continue;
    }
    p.x += p.vx * dt;
    p.y += p.vy * dt;
    p.vy += 90 * dt;

    const alpha = 1 - p.life / p.maxLife;
    ctx.save();
    ctx.globalAlpha = alpha;
    ctx.font = `${p.size}px sans-serif`;
    ctx.textAlign = "center";
    ctx.fillText(p.glyph, p.x, p.y);
    ctx.restore();
  }

  flushPropPositionsIfSettled();
  syncHitRects(now);
  rafId = requestAnimationFrame(tick);
}

rafId = requestAnimationFrame(tick);
