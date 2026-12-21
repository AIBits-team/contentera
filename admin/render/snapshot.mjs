// These values are set synchronously for one render, never across an await.
let data;
export function useSnapshot(value) {
  data = value;
}
export function picture(id) {
  return data.images[id];
}
export function articles() {
  return data.stories;
}
export function records() {
  throw Error('Live data widgets require a dynamic deployment.');
}
export function submitResponse() {
  throw Error('Forms require a dynamic deployment.');
}
