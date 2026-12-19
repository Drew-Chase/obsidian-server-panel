import Lenis from "lenis";
import { createContext, useContext, useEffect, useState, type RefObject } from "react";

export const SmoothScrollContext = createContext<Lenis | null>(null);

export function useSmoothScroll(): Lenis | null {
  return useContext(SmoothScrollContext);
}

export function useSmoothScroller(wrapper: RefObject<HTMLElement | null>): Lenis | null {
  const [scroller, setScroller] = useState<Lenis | null>(null);

  useEffect(() => {
    const element = wrapper.current;
    const content = element?.firstElementChild;
    if (!element || !content || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;

    const instance = new Lenis({
      wrapper: element,
      content: content as HTMLElement,
      eventsTarget: element,
      autoRaf: true,
      allowNestedScroll: true,
      // The observed boxes are viewport-sized, so the cached limit would go stale on route change.
      naiveDimensions: true,
      duration: 0.5,
      //easing: (t) => t,
      // Gecko reports a textarea's overflow as visible, so allowNestedScroll never sees it scroll.
      prevent: (node) => node instanceof Element && node.closest("[data-native-scroll], textarea") !== null,
    });
    setScroller(instance);
    return () => {
      instance.destroy();
      setScroller(null);
    };
  }, [wrapper]);

  return scroller;
}
