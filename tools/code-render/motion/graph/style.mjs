export const motionPalette = Object.freeze({
  canvas: "#191816",
  surface: "#252421",
  rule: "#5e5b56",
  muted: "#827d75",
  secondary: "#d1cac0",
  ink: "#f7f3ec",
  accent: "#f1b472",
});

export const motionType = Object.freeze({
  family: "Inter, sans-serif",
  regular: 400,
  strong: 600,
  title: 40,
  axis: 13,
  label: 17,
  value: 20,
});

export const groupDigits = text => text.replace(/^-?\d+/, digits =>
  digits.replace(/\B(?=(\d{3})+(?!\d))/g, ","));

export const valueStyle = Object.freeze({
  size: motionType.value, weight: motionType.strong, fill: motionPalette.ink, tabular: true,
});
export const labelStyle = Object.freeze({
  size: motionType.label, weight: motionType.regular, fill: motionPalette.secondary,
});
