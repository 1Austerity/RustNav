const casos = {
  async "una pagina que se llama como un archivo se abre"() {
    document.body.style.height = "500px";
    const mensaje = new Promise((bien) => addEventListener("message", (e) => bien(e.data), { once: true }));
    marco({ src: "/pagina.zip" });
    igual(await mensaje, "/pagina.zip");
  },
  async "download de otro sitio no vale"() {
    await turno();
    marco({ name: "otro" });
    const mensaje = new Promise((bien) => addEventListener("message", (e) => bien(e.data), { once: true }));
    enlace(`http://localhost:${location.port}/pagina.html`, "ajeno.html", { target: "otro" });
    igual(await mensaje, "/pagina.html");
  },
  async "un marco sin permiso no descarga"() {
    await turno();
    marco({ sandbox: "allow-scripts allow-same-origin", src: "/aislado.html" });
    await espera(700);
  },
  async "dos seguidas y un programa piden permiso"() {
    await turno();
    enlace("/x", "copia.txt");
    enlace("/x", "copia.txt");
    enlace("/x", "programa.exe");
    await espera(700);
  },
};
