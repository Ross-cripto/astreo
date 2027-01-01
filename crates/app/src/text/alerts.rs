use super::texts;

texts! {
	see_plan = "See the plan" / "Ver el plan";
	answer = "Answer" / "Responder";
	see = "See" / "Ver";
	plan_first = "Approve the plan before it starts." / "Aprueba el plan antes de empezar.";
	plan_for(reason: &str) = "{reason}: approve the plan before it starts." / "{reason}: aprueba el plan antes de empezar.";
	asks = "It needs your answer." / "Necesita tu respuesta.";
	finished = "It has finished." / "Ha terminado.";
	to_review[count] = "1 file to review." | "{count} files to review." / "1 archivo por revisar." | "{count} archivos por revisar.";
	bot_spoke = "It has something for you." / "Tiene algo para ti.";
	got_to_the_limit = "It got to your limit" / "Ha llegado a tu límite";
	waiting[count] = "1 task is waiting for you" | "{count} tasks are waiting for you" / "1 tarea te espera" | "{count} tareas te esperan";
	more[count] = "1 more is waiting" | "{count} more are waiting" / "Hay 1 más esperando" | "Hay {count} más esperando";
	stuck(what: &str, detail: &str) = "{what}. {detail}" / "{what}. {detail}";
}
