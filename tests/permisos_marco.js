async function loQuePuede() {
  const estado = async (name) => (await navigator.permissions.query({ name })).state;
  let mando = true;
  try { navigator.getGamepads(); } catch (e) { mando = e.name !== "SecurityError"; }
  return {
    avisos: Notification.permission,
    guardar: await estado("persistent-storage"),
    mando,
    completa: document.fullscreenEnabled,
    pantalla: await estado("screen-wake-lock"),
  };
}
