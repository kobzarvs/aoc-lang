//! Операции над наборами данных (раздел 9 спецификации): `++ -- & | ^`, поэлементная арифметика
//! и сравнения, дающие маску. Операнды — два списка одной длины или список и число.

use super::*;

fn container_element(ty: &Type) -> Option<&Type> {
    match ty {
        Type::List(item) | Type::Set(item) => Some(item),
        _ => None,
    }
}

impl<'a> Infer<'a> {
    /// Тип `a op b`, когда хотя бы один операнд — список или множество.
    ///
    /// `left`/`right` — решённые типы для решений, `raw_left`/`raw_right` — исходные типы операндов
    /// для унификации (подвижный литерал `2` должен связаться с дробным, а не со своим значением по умолчанию).
    pub(super) fn dataset_binary(
        &mut self,
        line: u32,
        op: BinOp,
        left: &Type,
        right: &Type,
        raw_left: &Type,
        raw_right: &Type,
    ) -> Type {
        // тип набора ещё неизвестен (первый проход): пусть его определит вызов функции;
        // неизвестный скаляр рядом с известным списком — подвижный литерал, он подстроится
        if matches!(left, Type::Error) || matches!(right, Type::Error) {
            return Type::Error;
        }
        if container_element(left).is_none() && container_element(right).is_none() {
            return self.silent();
        }
        let list_op = |op| {
            matches!(
                op,
                BinOp::Concat | BinOp::Exclude | BinOp::Intersect | BinOp::Union | BinOp::SymDiff
            )
        };
        let same_shape = |item: &Type| match left {
            Type::List(_) => Type::List(Box::new(item.clone())),
            _ => Type::Set(Box::new(item.clone())),
        };
        match (container_element(left), container_element(right)) {
            (Some(a), Some(b)) => match op {
                BinOp::Concat => {
                    if matches!(left, Type::List(_)) && matches!(right, Type::List(_)) {
                        self.unify(line, a, b);
                        Type::List(Box::new(a.clone()))
                    } else {
                        self.error(line, "++ сцепляет два списка (для строк + и ++ соединяют)")
                    }
                }
                BinOp::Exclude | BinOp::Intersect | BinOp::Union | BinOp::SymDiff => {
                    self.unify(line, a, b);
                    self.key_sites.push((line, a.clone()));
                    same_shape(a)
                }
                _ => {
                    // поэлементная арифметика двух списков одной длины
                    if !matches!(left, Type::List(_)) || !matches!(right, Type::List(_)) {
                        return self.error(
                            line,
                            "арифметика определена для списков; у множества элементы не пронумерованы",
                        );
                    }
                    let ok = self.numeric_element(line, a) & self.numeric_element(line, b);
                    if !ok {
                        return Type::Error;
                    }
                    self.unify(line, a, b);
                    Type::List(Box::new(a.clone()))
                }
            },
            (Some(item), None) | (None, Some(item)) => {
                let (container, scalar, raw_scalar) =
                    match (container_element(left), container_element(right)) {
                        (Some(_), None) => (left, right, raw_right),
                        _ => (right, left, raw_left),
                    };
                if !matches!(container, Type::List(_) | Type::Set(_)) {
                    // тип параметра ещё неизвестен в этом проходе: следующий проход возьмёт его из вызова
                    return self.silent();
                }
                if list_op(op) {
                    return self.error(
                        line,
                        "операции ++ -- & | ^ определены для двух списков или двух множеств",
                    );
                }
                if !matches!(container, Type::List(_)) {
                    return self.error(line, "арифметика определена для списка и числа; у множества элементы не пронумерованы");
                }
                let ok = self.numeric_element(line, item) & self.numeric_element(line, scalar);
                if !ok {
                    return Type::Error;
                }
                // литерал подстраивается под тип элементов: [1.5] * 2
                self.unify(line, item, raw_scalar);
                Type::List(Box::new(item.clone()))
            }
            (None, None) => unreachable!("хотя бы один операнд — список или множество"),
        }
    }

    /// Сравнение со списком даёт маску: `xs > 2`, `a == b`. `None` — маска не применима
    /// (скалярное сравнение, включая `Set == Set` и `Set != Set`).
    pub(super) fn dataset_compare(
        &mut self,
        line: u32,
        op: CmpOp,
        raw_left: &Type,
        left_expr: &Expr,
        raw_right: &Type,
        right_expr: &Expr,
    ) -> Option<Type> {
        let left = self.resolved_fresh(line, raw_left, Some(left_expr));
        let right = self.resolved_fresh(line, raw_right, Some(right_expr));
        if matches!(left, Type::Error) || matches!(right, Type::Error) {
            return Some(Type::Error);
        }
        let a = container_element(&left);
        let b = container_element(&right);
        let push_site = |this: &mut Self, item: &Type| {
            if matches!(op, CmpOp::Eq | CmpOp::Ne) {
                this.eq_sites.push((line, item.clone()));
            } else {
                this.ord_sites.push((line, item.clone()));
            }
        };
        match (a, b) {
            (Some(a), Some(b)) => match (&left, &right) {
                (Type::List(_), Type::List(_)) => {
                    push_site(self, a);
                    self.unify(line, a, b);
                    Some(Type::List(Box::new(Type::Bool)))
                }
                (Type::Set(_), Type::Set(_)) if matches!(op, CmpOp::Eq | CmpOp::Ne) => None,
                _ => {
                    let what = self.type_name(&right);
                    self.error(line, format!("маска получается при сравнении двух списков или списка с числом, а здесь {what}"));
                    Some(Type::Error)
                }
            },
            (Some(item), None) if matches!(left, Type::List(_)) => {
                push_site(self, item);
                self.unify(line, item, raw_right);
                Some(Type::List(Box::new(Type::Bool)))
            }
            (None, Some(item)) if matches!(right, Type::List(_)) => {
                push_site(self, item);
                self.unify(line, raw_left, item);
                Some(Type::List(Box::new(Type::Bool)))
            }
            _ => None,
        }
    }
}
