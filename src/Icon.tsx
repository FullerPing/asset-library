const solid = {
  play: "M7 4.5v15l12-7.5z",
  pause: "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z",
};
const line = {
  close: "M6 6l12 12M18 6L6 18",
  up: "M12 19V5M6 11l6-6 6 6",
  down: "M12 5v14M6 13l6 6 6-6",
  left: "M14.5 6l-6 6 6 6",
  right: "M9.5 6l6 6-6 6",
  home: "M4 11l8-7 8 7v8a1 1 0 01-1 1h-4v-6H9v6H5a1 1 0 01-1-1z",
  model: "M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9",
  material: "M12 3.5a8.5 8.5 0 100 17 8.5 8.5 0 000-17zM5 8c4 3 10 3 14 0M5 16c4-3 10-3 14 0",
  image: "M6 5h12a2 2 0 012 2v10a2 2 0 01-2 2H6a2 2 0 01-2-2V7a2 2 0 012-2zM4 16l5-5 4 4 3-3 4 4",
  audio: "M4 10v4M8 7v10M12 4v16M16 8v8M20 10v4",
  heart: "M12 20S4 15 4 9.3A4.2 4.2 0 0112 7a4.2 4.2 0 018 2.3C20 15 12 20 12 20z",
  review: "M12 3.5a8.5 8.5 0 100 17 8.5 8.5 0 000-17zM9.6 9.6a2.4 2.4 0 114 1.9c-.9.7-1.6 1.2-1.6 2.2M12 16.6v.1",
  hidden: "M3 12s3.5-6 9-6 9 6 9 6-3.5 6-9 6-9-6-9-6zM4 20L20 4",
  search: "M11 5a6 6 0 100 12 6 6 0 000-12zM15.5 15.5L20 20",
  plus: "M12 5v14M5 12h14",
  check: "M5 12.5l4.5 4.5L19 7.5",
  dock: "M5.5 5h13a2 2 0 012 2v10a2 2 0 01-2 2h-13a2 2 0 01-2-2V7a2 2 0 012-2zM14.5 5v14",
  full: "M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7",
  sun: "M12 8a4 4 0 100 8 4 4 0 000-8zM12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6L7 7M17 17l1.4 1.4M5.6 18.4L7 17M17 7l1.4-1.4",
  settings: "M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4",
};
export type IconName = keyof typeof solid | keyof typeof line;
export const Icon = ({ name }: { name: IconName }) => (
  <svg className={name in solid ? "ic solid" : "ic"} viewBox="0 0 24 24" aria-hidden="true"><path d={(solid as Record<string, string>)[name] ?? line[name as keyof typeof line]} /></svg>
);
export const Logo = () => (
  <svg className="logo-mark" viewBox="0 0 24 24" aria-hidden="true">
    <path fill="#8cc8ff" d="M12 3l8 4.6-8 4.6-8-4.6z" /><path fill="#4a94d6" d="M4 7.6l8 4.6V21l-8-4.6z" /><path fill="#2c6ba8" d="M20 7.6l-8 4.6V21l8-4.6z" />
  </svg>
);
