use crate::plan::{Plan, PlanRule};

const HANDED_IN: &str = r#"{
	"parts": [
		{"what": "Bizum junto a la tarjeta", "detail": "Misma página de pago, con tu banco de ahora"},
		{"what": "Apuntar el pago solo cuando el banco lo confirme", "detail": "Si tarda, el pedido queda en espera"},
		{"what": "Devolver desde el pedido", "detail": "Igual que una tarjeta"}
	],
	"leaves": "Pagos con tarjeta ni pedidos ya hechos",
	"proof": "Con el banco en modo de prueba",
	"files": [
		"src/pago/Pago.tsx",
		"src/pago/Bizum.tsx",
		"src/pago/banco.ts",
		"src/pago/confirmar.ts",
		"src/pedido/Pedido.tsx",
		"src/pedido/devolver.ts",
		"pruebas/bizum.test.ts",
		"pruebas/devolver.test.ts"
	],
	"touches": ["payments"]
}"#;

/// The plan of «Pago con Bizum», which waits for a yes.
pub fn plan() -> Plan {
	Plan::read(HANDED_IN, None, &PlanRule::default()).expect("the sample is valid")
}
