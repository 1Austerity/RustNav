// Aquí no hay `requestAnimationFrame` ni otras animaciones: nada más obliga a dibujar.
const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));
const nuevo = (estilo = "") => {
  const elemento = document.createElement("div");
  elemento.style.cssText = "width: 20px; height: 20px;" + estilo;
  document.body.append(elemento);
  elemento.getBoundingClientRect();
  return elemento;
};

const casos = {
  async "animate() avisa aunque no se note nada"() {
    const caja = nuevo();
    for (let i = 0; i < 12; i++) {
      const animacion = caja.animate({ opacity: 1 }, { duration: 1, fill: "forwards" });
      await Promise.race([animacion.finished, espera(1000)]);
      igual([i, animacion.playState], [i, "finished"]);
      await espera(i % 3 ? 0 : 40);
    }
    caja.remove();
  },
  async "una animación CSS sigue aunque cada fotograma sea igual"() {
    const estilo = document.createElement("style");
    estilo.textContent = `@keyframes igual {
      from { transform: translateX(0px) translateX(100px) }
      to { transform: translateX(100px) translateX(0px) }
    }`;
    document.head.append(estilo);
    const caja = nuevo("animation: igual 0.2s linear infinite");
    let vueltas = 0;
    caja.addEventListener("animationiteration", () => vueltas++);
    await espera(1500);
    igual(vueltas >= 4, true);
    caja.remove();
  },
  async "una transición que no se ve también acaba"() {
    const caja = nuevo("transform: none; transition: transform 0.2s");
    let final = false;
    caja.addEventListener("transitionend", () => (final = true));
    caja.style.transform = "translateX(0px)";
    await espera(1000);
    igual(final, true);
    caja.remove();
  },
};
