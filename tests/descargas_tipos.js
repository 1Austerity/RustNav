const casos = {
  async "adjunto al navegar"() {
    document.body.style.height = "500px";
    await turno();
    location.href = "/a?adjunto=adjunto.html";
    await espera(500);
    igual(location.pathname, "/todos");
  },
  async "adjunto tras una redireccion"() {
    await turno();
    location.href = "/a?va=/b?adjunto=redirigido.html";
    await espera(500);
  },
  async "enlace con download"() {
    await turno();
    enlace("/pagina.html", "enlace.html");
  },
  async "enlace con download redirigido"() {
    await turno();
    enlace("/c?va=/pagina.html", "enlace-redirigido.html");
  },
  async "blob revocado al momento"() {
    await turno();
    const url = URL.createObjectURL(new Blob(["año\n"], { type: "text/plain" }));
    enlace(url, "../blob.txt");
    URL.revokeObjectURL(url);
  },
  async "direccion data"() {
    await turno();
    enlace("data:text/csv,a%2Cb", "datos");
  },
  async "formulario"() {
    await turno();
    const f = Object.assign(document.createElement("form"), { method: "post", action: "/f?adjunto=formulario.html" });
    document.body.append(f);
    f.submit();
    await espera(500);
  },
  async "tipo que no se puede ensenar en un marco"() {
    await turno();
    marco({ src: "/marco.bin" });
  },
  async "pestana nueva y archivo lento"() {
    await turno();
    enlace("/lento/pestana.zip", undefined, { target: "_blank" });
    // La pestaña vacía se cierra y esta vuelve a verse: sin eso no llegarían más pulsaciones.
    await turno();
  },
  async "archivo cortado a medias"() {
    await turno();
    enlace("/corta-siempre/cortado.zip");
    await espera(500);
  },
};
