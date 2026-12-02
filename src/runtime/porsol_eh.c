/* Runtime de exceções para o alvo LLVM (somente programas com EH).
 *
 * `porsol_rethrow` relança a exceção capturada (o unwind header
 * entregue pelo landingpad). Usa `_Unwind_RaiseException` — uma
 * busca de handler completa — e não `_Unwind_Resume`, que retoma o
 * handler cacheado da fase 1 e impediria redirecionar a exceção para
 * o `tente` externo.
 */
#ifdef _WIN32
#define _CRT_SECURE_NO_WARNINGS
#endif

#include <stdlib.h>

#if defined(__has_include)
#if __has_include(<unwind.h>)
#include <unwind.h>
#define POR_SOL_HAS_UNWIND_H 1
#endif
#endif

#ifndef POR_SOL_HAS_UNWIND_H
struct _Unwind_Exception;
enum _Unwind_Reason_Code;
_Unwind_Reason_Code _Unwind_RaiseException(struct _Unwind_Exception *);
#endif

void porsol_rethrow(void *unwind_header) {
    _Unwind_RaiseException((struct _Unwind_Exception *)unwind_header);
    /* Só retorna em erro fatal de unwind (sem handler etc.). */
    abort();
}
