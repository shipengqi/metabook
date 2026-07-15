// Limits concurrent screencap requests to avoid overwhelming ADB daemon and system resources.
let activeRequests = 0;
const MAX_CONCURRENT = 5;
const waitQueue: Array<() => void> = [];

export async function acquireScreencapSlot(): Promise<() => void> {
  if (activeRequests < MAX_CONCURRENT) {
    activeRequests++;
    return makeRelease();
  }
  return new Promise<() => void>((resolve) => {
    waitQueue.push(() => {
      activeRequests++;
      resolve(makeRelease());
    });
  });
}

function makeRelease(): () => void {
  return () => {
    activeRequests--;
    const next = waitQueue.shift();
    if (next) next();
  };
}
