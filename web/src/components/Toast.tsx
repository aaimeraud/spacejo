/** Message passager en haut de l'écran, avec un bouton pour le fermer. `info` : simple information (`role="status"`) ;
 * sinon, une erreur annoncée aussitôt aux lecteurs d'écran (`role="alert"`). */
export function Toast({ message, info = false, onClose }: { message: string; info?: boolean; onClose: () => void }) {
  return (
    <p className={info ? "toast toast-info" : "toast"} role={info ? "status" : "alert"}>
      {message}
      <button type="button" className="toast-close" onClick={onClose} aria-label="Fermer le message">
        ×
      </button>
    </p>
  );
}
