// How the page talks to the desktop engine without ever being locked out of it (#551).
//
// Engine commands go one after another, in the order they were asked (they run off the window's thread, #296). That
// queue must hold only what a person or a plugin asked for. The 700 ms "did another program change the model?" poll
// is different: asked afresh every tick, it used to queue behind itself too, so on a machine where the engine
// answered slower than that (or once, never) the polls piled up in front of every click, and nothing the person
// did was ever reached. A poll now waits for its own last answer instead of adding another, and does not wait in
// the commands' line at all.

/** A line of calls that run one after another, whatever happens to the one before. */
export function callQueue() {
  let last: Promise<unknown> = Promise.resolve();
  let waiting = 0;
  return {
    /** Run `call` once everything asked before it has settled (answered or failed). */
    inOrder<T>(call: () => Promise<T>): Promise<T> {
      waiting++;
      const mine = last.then(call, call);
      last = mine.then(
        () => void waiting--,
        () => void waiting--,
      );
      return mine;
    },
    /** How many calls are asked and not yet answered. */
    get waiting() {
      return waiting;
    },
  };
}

/**
 * `poll` made safe to call on a timer: while an earlier call is still waiting for its answer, a new call does not start
 * another (it returns `skipped`). A call that fails is not a stuck one: the next tick asks again.
 */
export function oneAtATime<T, S = undefined>(poll: () => Promise<T>, skipped?: S): () => Promise<T | S | undefined> {
  let busy = false;
  return async () => {
    if (busy) return skipped;
    busy = true;
    try {
      return await poll();
    } finally {
      busy = false;
    }
  };
}

/** Stop waiting immediately, but keep any native work already in flight in its
 * original queue position. A queued pass checks the signal before it starts. */
export function waitForPass<T>(signal: AbortSignal, submit: (start: () => Promise<T | undefined>) => Promise<T | undefined>, pass: () => Promise<T>): Promise<T | undefined> {
  if (signal.aborted) return Promise.resolve(undefined);
  return new Promise<T | undefined>((resolve, reject) => {
    const stop = () => resolve(undefined);
    signal.addEventListener("abort", stop, { once: true });
    submit(async () => signal.aborted ? undefined : pass()).then(resolve, reject).finally(() => signal.removeEventListener("abort", stop));
  });
}
